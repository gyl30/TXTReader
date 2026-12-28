use x11rb::{
    connection::Connection,
    protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask},
};

/// EWMH leaves the previous window geometry and maximization state with the window manager.
pub fn set_fullscreen(window: u32, enabled: bool) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, screen) = x11rb::connect(None)?;
    let state = conn.intern_atom(false, b"_NET_WM_STATE")?;
    let fullscreen = conn.intern_atom(false, b"_NET_WM_STATE_FULLSCREEN")?;
    let event = ClientMessageEvent::new(
        32,
        window,
        state.reply()?.atom,
        [u32::from(enabled), fullscreen.reply()?.atom, 0, 1, 0],
    );
    send(&conn, screen, event)
}

/// floem-winit 0.29 sends 1 (NormalState) instead of ICCCM's 3 (IconicState).
pub fn minimize(window: u32) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, screen) = x11rb::connect(None)?;
    let state = conn.intern_atom(false, b"WM_CHANGE_STATE")?.reply()?.atom;
    send(
        &conn,
        screen,
        ClientMessageEvent::new(32, window, state, [3, 0, 0, 0, 0]),
    )
}

fn send(
    conn: &impl Connection,
    screen: usize,
    event: ClientMessageEvent,
) -> Result<(), Box<dyn std::error::Error>> {
    conn.send_event(
        false,
        conn.setup().roots[screen].root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )?
    .check()?;
    Ok(())
}
