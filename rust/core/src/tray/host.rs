//! Floem and Makepad destroy the last X11 window before application code can
//! cancel a close. Keep the indicator alive across native window lifetimes.
use super::{Event, Indicator};
use crate::{Desktop, Screen, theme::Theme};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    io::{self, BufReader, Write},
    os::{
        fd::{AsFd, OwnedFd},
        unix::{
            ffi::{OsStrExt, OsStringExt},
            net::UnixStream,
            process::CommandExt,
        },
    },
    process::{Command, ExitCode, Stdio},
    sync::mpsc,
};
use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask};

const WINDOW: &str = "txtreader-tray-window";

#[derive(Serialize, Deserialize)]
pub(crate) struct TraySession {
    pub path: OsString,
    pub digest: String,
    pub query: String,
    pub selected: usize,
    pub center_match: bool,
    pub tab: crate::Tab,
}

#[derive(Serialize, Deserialize)]
enum Update {
    Window(Window),
    Session(TraySession),
}

#[derive(Serialize, Deserialize)]
struct Window {
    id: u32,
    theme: Theme,
    path: Option<Vec<u8>>,
}

#[derive(Default)]
pub struct Reporter {
    last: Option<(u32, Theme, u64)>,
}

impl Reporter {
    pub fn update(&mut self, id: u32, desktop: &Desktop, screen: &Screen) {
        let theme = screen.theme;
        let state = (id, theme, screen.book_revision);
        if self.last.replace(state) == Some(state) || !is_window() {
            return;
        }
        let window = Window {
            id,
            theme,
            path: desktop
                .current_path()
                .map(|p| p.as_os_str().as_bytes().to_owned()),
        };
        send_update(Update::Window(window));
    }
}

fn channel() -> io::Result<UnixStream> {
    io::stdin()
        .as_fd()
        .try_clone_to_owned()
        .map(UnixStream::from)
}

fn send_update(update: Update) {
    if let Ok(mut channel) = channel()
        && let Ok(data) = serde_json::to_vec(&update)
    {
        let _ = channel.write_all(&data);
    }
}

pub(crate) fn send_session(session: TraySession) {
    send_update(Update::Session(session))
}

pub(crate) fn receive_session() -> Option<TraySession> {
    if !is_window() {
        return None;
    }
    serde_json::from_reader(BufReader::new(channel().ok()?)).ok()
}

pub(crate) fn is_window() -> bool {
    std::env::args_os()
        .next()
        .is_some_and(|name| name == WINDOW)
}

enum Message {
    Tray(Event),
    Ready(Window),
    Session(TraySession),
    Closed(bool),
}

fn launch(
    path: Option<OsString>,
    session: Option<TraySession>,
    send: mpsc::Sender<Message>,
) -> io::Result<()> {
    let (input, output) = UnixStream::pair()?;
    let mut child = Command::new("/proc/self/exe")
        .arg0(WINDOW)
        .args(path)
        .stdin(Stdio::from(OwnedFd::from(output)))
        .spawn()?;
    std::thread::spawn(move || {
        if let Some(session) = session
            && let Ok(data) = serde_json::to_vec(&session)
        {
            let _ = (&input).write_all(&data);
        }
        let _ = input.shutdown(std::net::Shutdown::Write);
        let updates = serde_json::Deserializer::from_reader(BufReader::new(input)).into_iter();
        for update in updates {
            let message = match update {
                Ok(Update::Window(window)) => Message::Ready(window),
                Ok(Update::Session(session)) => Message::Session(session),
                Err(_) => break,
            };
            if send.send(message).is_err() {
                break;
            }
        }
        let _ = send.send(Message::Closed(child.wait().is_ok_and(|s| s.success())));
    });
    Ok(())
}

fn command(id: u32, event: Event) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, _) = x11rb::connect(None)?;
    match event {
        Event::Quit => {
            let protocols = conn.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
            let delete = conn.intern_atom(false, b"WM_DELETE_WINDOW")?.reply()?.atom;
            let close = ClientMessageEvent::new(32, id, protocols, [delete, 0, 0, 0, 0]);
            conn.send_event(false, id, EventMask::NO_EVENT, close)?
                .check()?;
        }
        Event::Toggle => conn.unmap_window(id)?.check()?,
        Event::Restore => conn.map_window(id)?.check()?,
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum State {
    Starting,
    Visible(u32),
    Hidden(u32),
    Closed,
    Reopening,
    Quitting,
}

pub fn run_if_available() -> Option<ExitCode> {
    if is_window() {
        return None;
    }
    let (send, receive) = mpsc::channel();
    let events = send.clone();
    let tray = Indicator::connect_winit(Theme::default(), move |event| {
        let _ = events.send(Message::Tray(event));
    })?;
    let mut book = std::env::args_os().nth(1);
    launch(book.clone(), None, send.clone()).ok()?;
    let mut session = None;
    let mut state = State::Starting;
    let mut host_lost = false;
    for message in receive {
        use Message::*;
        if let Tray(event) = message {
            host_lost = matches!(event, Event::Restore) && !tray.available();
        }
        state = match (state, message) {
            (_, Session(snapshot)) => {
                book = Some(snapshot.path.clone());
                session = Some(snapshot);
                state
            }
            (_, Ready(window)) => {
                tray.set_theme(window.theme);
                book = window.path.map(OsString::from_vec);
                match state {
                    State::Starting => State::Visible(window.id),
                    State::Quitting => {
                        let _ = command(window.id, Event::Quit);
                        State::Quitting
                    }
                    _ => state,
                }
            }
            (_, Closed(false)) => return Some(ExitCode::FAILURE),
            (State::Quitting | State::Starting, Closed(true))
            | (State::Closed, Tray(Event::Quit)) => break,
            (State::Reopening, Closed(true)) | (State::Closed, Tray(_)) => {
                if let Err(e) = launch(book.clone(), session.take(), send.clone()) {
                    eprintln!("无法恢复阅读窗口，{e}");
                    return Some(ExitCode::FAILURE);
                }
                State::Starting
            }
            (_, Closed(true)) if host_lost && !tray.available() => break,
            (_, Closed(true)) => State::Closed,
            (State::Starting | State::Reopening, Tray(Event::Quit)) => State::Quitting,
            (State::Visible(id) | State::Hidden(id), Tray(Event::Quit)) => {
                if let Err(e) = command(id, Event::Quit) {
                    eprintln!("无法通知阅读窗口退出，{e}");
                }
                State::Quitting
            }
            (State::Visible(id), Tray(Event::Toggle)) if tray.available() => {
                match command(id, Event::Toggle) {
                    Ok(()) => State::Hidden(id),
                    Err(_) => State::Reopening,
                }
            }
            (State::Hidden(id), Tray(_)) | (State::Visible(id), Tray(Event::Restore)) => {
                match command(id, Event::Restore) {
                    Ok(()) => State::Visible(id),
                    Err(_) => State::Reopening,
                }
            }
            _ => state,
        };
    }
    Some(ExitCode::SUCCESS)
}
