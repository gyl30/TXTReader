use x11rb::{
    connection::Connection,
    protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask},
};

/// EWMH leaves the previous window geometry and maximization state with the window manager.
pub fn set_fullscreen(window: u32, enabled: bool) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let state = conn.intern_atom(false, b"_NET_WM_STATE")?;
    let fullscreen = conn.intern_atom(false, b"_NET_WM_STATE_FULLSCREEN")?;
    let event = ClientMessageEvent::new(
        32,
        window,
        state.reply()?.atom,
        [u32::from(enabled), fullscreen.reply()?.atom, 0, 1, 0],
    );
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )?
    .check()?;
    Ok(())
}
