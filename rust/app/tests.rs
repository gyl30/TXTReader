use super::*;
use egui::{Event, RawInput, Rect};

fn press(app: &mut App, ctx: &egui::Context, key: Key, text: &str) {
    let event = |pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Default::default(),
    };
    let mut events = vec![event(true)];
    if !text.is_empty() {
        events.push(Event::Text(text.into()));
    }
    events.push(event(false));
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1000., 620.),
        )),
        events,
        ..Default::default()
    };
    let _ = ctx.run_ui(raw, |ui| app.frame(ui));
}

#[test]
fn search_input_does_not_bookmark_and_return_selects_only_first_match() {
    let mut app = App::default();
    let ctx = egui::Context::default();
    let text = format!(
        "第一章\n{}m\n第二章\nm\n{}",
        "正文\n".repeat(80),
        "尾声。\n".repeat(80)
    );
    let chapters = crate::book::chapters(&text, "").unwrap();
    let first = text.find('m').unwrap();
    let second = text.rfind('m').unwrap();
    app.history.open("读本.txt".into(), &text, String::new());
    app.reader = Some(Reader::new(
        Book {
            text,
            chapters,
            encoding: "UTF-8",
        },
        0,
    ));
    press(&mut app, &ctx, Key::Slash, "/");
    assert!(app.search_open);
    press(&mut app, &ctx, Key::M, "m");
    press(&mut app, &ctx, Key::Enter, "");
    assert!(app.search_open);
    press(&mut app, &ctx, Key::Escape, "");
    assert!(!app.search_open);
    assert!(app.history.recent[0].bookmarks.is_empty());
    assert_eq!(app.reader.as_ref().unwrap().search.active(), Some(first));
    assert!(app.history.recent[0].position < first);
    press(&mut app, &ctx, Key::N, "n");
    assert_eq!(app.reader.as_ref().unwrap().search.active(), Some(second));
    let top = app.reader.as_ref().unwrap().view.top_line().start;
    assert!(top < second);
    press(&mut app, &ctx, Key::M, "m");
    assert_eq!(app.history.recent[0].bookmarks, [top]);
    press(&mut app, &ctx, Key::Quote, "'");
    press(&mut app, &ctx, Key::F11, "");
    press(&mut app, &ctx, Key::Delete, "");
    assert_eq!(app.history.current().bookmarks, [top]);
    press(&mut app, &ctx, Key::Quote, "'");
    assert!(!app.fullscreen);
    press(&mut app, &ctx, Key::Delete, "");
    assert!(app.history.recent[0].bookmarks.is_empty());
}

#[test]
fn escape_cancels_clear_without_changing_history() {
    let mut app = App::default();
    let ctx = egui::Context::default();
    app.history.open("读本.txt".into(), "正文", String::new());
    app.confirm_clear = true;
    press(&mut app, &ctx, Key::Escape, "");
    assert!(!app.confirm_clear);
    assert_eq!(app.history.recent.len(), 1);
}
