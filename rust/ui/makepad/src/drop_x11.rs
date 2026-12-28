//! Makepad 1.0 的 X11 后端未处理选区内容，通过 XdndProxy 接收文件。
use makepad_widgets::SignalToUI;
use std::{path::PathBuf, sync::mpsc};
use txtreader_core::commands::dropped_uri;
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
    wrapper::ConnectionExt as _,
};

x11rb::atom_manager! {
    Atoms: Cookies {
        XdndAware, XdndProxy, XdndEnter, XdndPosition, XdndStatus, XdndDrop, XdndLeave,
        XdndSelection, XdndFinished, XdndActionCopy, XdndTypeList, UriList: b"text/uri-list",
    }
}

enum Drag {
    Idle,
    Offered(Window),
    Requested(Window, Timestamp),
}

#[derive(Default)]
pub struct Drops(Option<mpsc::Receiver<PathBuf>>);

impl Drops {
    pub fn listen(&mut self, window: Window) {
        if self.0.is_some() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.0 = Some(rx);
        std::thread::spawn(move || {
            if let Err(error) = receive(window, tx) {
                eprintln!("无法接收 X11 文件拖放，{error}");
            }
        });
    }

    pub fn take(&self) -> Option<PathBuf> {
        self.0.as_ref()?.try_recv().ok()
    }
}

impl Atoms {
    fn offers_files(&self, conn: &impl Connection, data: [u32; 5]) -> bool {
        if data[1] & 1 == 0 {
            return data[2..].contains(&self.UriList);
        }
        let types = conn.get_property(false, data[0], self.XdndTypeList, AtomEnum::ATOM, 0, 256);
        types
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|p| {
                p.type_ == u32::from(AtomEnum::ATOM)
                    && p.value32()
                        .is_some_and(|mut types| types.any(|ty| ty == self.UriList))
            })
    }

    fn read_path(&self, conn: &impl Connection, proxy: Window) -> Option<PathBuf> {
        const MAX_BYTES: u32 = 64 * 1024;
        let data = conn
            .get_property(
                true,
                proxy,
                self.XdndSelection,
                self.UriList,
                0,
                MAX_BYTES / 4,
            )
            .ok()?
            .reply()
            .ok()?;
        if data.type_ != self.UriList || data.format != 8 || data.bytes_after != 0 {
            return None;
        }
        dropped_uri(std::str::from_utf8(&data.value).ok()?)
    }
}

fn receive(
    window: Window,
    tx: mpsc::SyncSender<PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, _) = x11rb::connect(None)?;
    let mut hints = x11rb::properties::WmSizeHints::get_normal_hints(&conn, window)?
        .reply()?
        .unwrap_or_default();
    hints.min_size = Some((
        txtreader_core::toolbar::MIN_WIDTH as i32,
        txtreader_core::toolbar::MIN_HEIGHT as i32,
    ));
    hints.set_normal_hints(&conn, window)?;
    let a = Atoms::new(&conn)?.reply()?;
    let proxy = conn.generate_id()?;
    let attrs = CreateWindowAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
    conn.create_window(
        0,
        proxy,
        window,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &attrs,
    )?
    .check()?;
    conn.change_property32(PropMode::REPLACE, proxy, a.XdndAware, AtomEnum::ATOM, &[5])?;
    for id in [proxy, window] {
        conn.change_property32(
            PropMode::REPLACE,
            id,
            a.XdndProxy,
            AtomEnum::WINDOW,
            &[proxy],
        )?;
    }
    let selection = a.XdndSelection;
    let respond = |source, kind, accepted| {
        let mut data = [window, u32::from(accepted), 0, 0, 0];
        if accepted {
            data[if kind == a.XdndFinished { 2 } else { 4 }] = a.XdndActionCopy;
        }
        let event = ClientMessageEvent::new(32, source, kind, data);
        conn.send_event(false, source, EventMask::NO_EVENT, event)?
            .ignore_error();
        conn.flush()
    };
    let mut drag = Drag::Idle;
    conn.flush()?;
    loop {
        match conn.wait_for_event()? {
            Event::DestroyNotify(_) => return Ok(()),
            Event::ClientMessage(e) if e.window == window && e.format == 32 => {
                let data = e.data.as_data32();
                let source = data[0];
                if source <= 1 {
                    continue;
                }
                if e.type_ == a.XdndEnter {
                    drag = if a.offers_files(&conn, data) {
                        Drag::Offered(source)
                    } else {
                        Drag::Idle
                    };
                } else if e.type_ == a.XdndPosition {
                    let accept = matches!(drag, Drag::Offered(id) if id == source);
                    respond(source, a.XdndStatus, accept)?;
                } else if e.type_ == a.XdndLeave {
                    drag = Drag::Idle;
                } else if e.type_ == a.XdndDrop
                    && matches!(drag, Drag::Offered(id) if id == source)
                    && conn.get_selection_owner(selection)?.reply()?.owner == source
                {
                    drag = Drag::Requested(source, data[2]);
                    conn.convert_selection(proxy, selection, a.UriList, selection, data[2])?;
                    conn.flush()?;
                }
            }
            Event::SelectionNotify(e)
                if e.requestor == proxy
                    && e.selection == a.XdndSelection
                    && e.target == a.UriList =>
            {
                let Drag::Requested(source, time) = drag else {
                    continue;
                };
                if e.time != time {
                    continue;
                }
                drag = Drag::Idle;
                let accepted = e.property == selection
                    && conn.get_selection_owner(selection)?.reply()?.owner == source
                    && a.read_path(&conn, proxy)
                        .is_some_and(|path| tx.try_send(path).is_ok());
                if accepted {
                    SignalToUI::set_ui_signal();
                }
                respond(source, a.XdndFinished, accepted)?;
            }
            _ => {}
        }
    }
}
