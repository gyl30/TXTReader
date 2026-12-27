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

fn reading(text: String) -> App {
    let mut app = App::default();
    let chapters = crate::book::chapters(&text, "").unwrap();
    app.history.open("读本.txt".into(), &text, String::new());
    app.reader = Some(Reader::new(
        Book {
            text,
            chapters,
            encoding: "UTF-8",
        },
        0,
    ));
    app
}

#[test]
fn clearing_search_preserves_bookmarks_and_empty_submit_hides_find_bar() {
    let mut app = reading("正文 m".into());
    let ctx = egui::Context::default();
    press(&mut app, &ctx, Key::Slash, "/");
    press(&mut app, &ctx, Key::M, "m");
    press(&mut app, &ctx, Key::Enter, "");
    press(&mut app, &ctx, Key::Quote, "'");
    assert_eq!(app.tab, Tab::Marks);
    press(&mut app, &ctx, Key::Slash, "/");
    press(&mut app, &ctx, Key::Backspace, "");
    assert!(app.reader.as_ref().unwrap().search.hits.is_empty());
    assert_eq!(app.tab, Tab::Marks);
    assert!(app.search_open);
    press(&mut app, &ctx, Key::Enter, "");
    assert!(!app.search_open);
}

#[test]
fn submitting_in_fullscreen_hides_find_bar_and_keeps_navigation() {
    let mut app = reading("m m".into());
    let ctx = egui::Context::default();
    press(&mut app, &ctx, Key::F11, "");
    press(&mut app, &ctx, Key::Slash, "/");
    press(&mut app, &ctx, Key::M, "m");
    press(&mut app, &ctx, Key::Enter, "");
    assert!(app.fullscreen);
    assert!(!app.search_open);
    press(&mut app, &ctx, Key::N, "n");
    assert_eq!(app.reader.as_ref().unwrap().search.active(), Some(2));
}

#[test]
fn search_input_does_not_bookmark_and_return_selects_only_first_match() {
    let ctx = egui::Context::default();
    let text = format!(
        "第一章\n{}m\n第二章\nm\n{}",
        "正文\n".repeat(80),
        "尾声。\n".repeat(80)
    );
    let first = text.find('m').unwrap();
    let second = text.rfind('m').unwrap();
    let mut app = reading(text);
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

#[test]
fn keyboard_scroll_counts_pixels_through_chapter_and_paragraph_space() {
    let text = (1..=3)
        .map(|i| {
            format!(
                "第{i}章 夜航\n风从河面吹来。\n船尾的灯亮了。\n岸边有人招手。\n钟声传到对岸。\n"
            )
        })
        .collect::<String>();
    let mut app = reading(text.clone());
    let ctx = egui::Context::default();
    press(&mut app, &ctx, Key::Home, "");
    for i in 1..=2 {
        let start = text.find(&format!("第{i}章")).unwrap();
        let second = start + text[start..].find("船尾").unwrap();
        for _ in 0..2 {
            press(&mut app, &ctx, Key::J, "j");
        }
        press(&mut app, &ctx, Key::M, "m");
        assert_eq!(app.history.current().bookmarks.last(), Some(&start));
        for _ in 0..2 {
            press(&mut app, &ctx, Key::J, "j");
        }
        press(&mut app, &ctx, Key::M, "m");
        assert_eq!(app.history.current().bookmarks.last(), Some(&second));
        for _ in 0..4 {
            press(&mut app, &ctx, Key::K, "k");
        }
        assert_eq!(app.reader.as_ref().unwrap().view.position(), start);
        for _ in 0..2 {
            press(&mut app, &ctx, Key::CloseBracket, "]");
        }
    }
}

#[test]
fn browsing_large_search_groups_preserves_the_hit_until_a_row_is_clicked() {
    let text = format!("x first\n{}x last\n", "x\n".repeat(99_999));
    let mut app = reading(text);
    let reader = app.reader.as_mut().unwrap();
    reader.search = crate::reader::Search::find(&reader.book.text, "x");
    app.tab = Tab::Matches;
    app.reveal = true;
    let ctx = egui::Context::default();
    let frame = |app: &mut App, events| {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(720., 430.),
            )),
            events,
            ..Default::default()
        };
        ctx.run_ui(raw, |ui| app.sidebar(ui))
    };
    let click = |app: &mut App, label: &str| {
        let output = frame(app, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("未找到 {label}"));
        for pressed in [true, false] {
            frame(
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    };
    frame(&mut app, vec![]);
    click(&mut app, "下一组");
    assert_eq!(app.reader.as_ref().unwrap().search.selected, 0);
    click(&mut app, "x last");
    assert_eq!(app.reader.as_ref().unwrap().search.selected, 100_000);
    click(&mut app, "上一组");
    assert_eq!(app.reader.as_ref().unwrap().search.selected, 100_000);
    click(&mut app, "下一组");
    press(&mut app, &ctx, Key::N, "n");
    assert_eq!(app.reader.as_ref().unwrap().search.selected, 0);
    click(&mut app, "x first");
    assert_eq!(app.reader.as_ref().unwrap().search.selected, 0);
}
