use super::*;
use egui::{Event, Key, RawInput, Rect};

const WINDOW: egui::Vec2 = egui::vec2(crate::toolbar::DEFAULT_WIDTH as f32, 768.);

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
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, WINDOW)),
        events,
        ..Default::default()
    };
    let _ = ctx.run_ui(raw, |ui| app.frame(ui));
}

fn finish_open(app: &mut App, ctx: &egui::Context) {
    let start = Instant::now();
    while app.opening.busy() {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
        app.finish_open(ctx);
    }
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
fn opening_unreadable_book_leaves_reader_but_failed_redecode_preserves_it() {
    let ctx = egui::Context::default();
    let mut app = reading("山色空濛".into());
    app.input = "山色".into();
    app.search_open = true;
    app.search();
    let directory = std::env::current_dir().unwrap();
    app.load(&ctx, directory.clone(), None);
    finish_open(&mut app, &ctx);
    assert_eq!(app.reader.as_ref().unwrap().search.hits.len(), 1);
    assert!(app.search_open);
    app.open(&ctx, directory);
    finish_open(&mut app, &ctx);
    assert!(app.reader.is_none());
    assert!(app.input.is_empty() && !app.search_open);
    assert!(app.notice.is_some());
    assert_eq!(app.history.recent.len(), 1);
}

#[test]
fn clearing_search_preserves_bookmarks_and_empty_submit_returns_to_reading() {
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
    let frame = reader_frame(&ctx)(&mut app, vec![]);
    assert!(frame.shapes.iter().any(|s| matches!(
        &s.shape, egui::Shape::Text(t) if t.galley.text() == "搜索…"
    )));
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
    assert!(app.fullscreen);
    press(&mut app, &ctx, Key::Escape, "");
    press(&mut app, &ctx, Key::Quote, "'");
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
        for _ in 0..1 {
            press(&mut app, &ctx, Key::J, "j");
        }
        press(&mut app, &ctx, Key::M, "m");
        assert_eq!(app.history.current().bookmarks.last(), Some(&start));
        for _ in 0..2 {
            press(&mut app, &ctx, Key::J, "j");
        }
        press(&mut app, &ctx, Key::M, "m");
        assert_eq!(app.history.current().bookmarks.last(), Some(&second));
        for _ in 0..3 {
            press(&mut app, &ctx, Key::K, "k");
        }
        assert_eq!(app.reader.as_ref().unwrap().view.position(), start);
        for _ in 0..2 {
            press(&mut app, &ctx, Key::CloseBracket, "]");
        }
    }
}

fn click_button(
    app: &mut App,
    frame: &impl Fn(&mut App, Vec<Event>) -> egui::FullOutput,
    label: &str,
) {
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
}

fn reader_frame(ctx: &egui::Context) -> impl Fn(&mut App, Vec<Event>) -> egui::FullOutput + '_ {
    |app, events| {
        ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, WINDOW)),
                events,
                ..Default::default()
            },
            |ui| app.frame(ui),
        )
    }
}

#[test]
fn toolbar_keeps_primary_actions_on_one_row_before_and_during_scrolling() {
    let ctx = egui::Context::default();
    crate::appearance::setup(&ctx);
    crate::appearance::install_fonts(&ctx, "");
    let mut app = reading("第1章 山海\n竹林\n".repeat(60));
    app.history.preferences.sidebar = false;
    let frame = reader_frame(&ctx);
    let _ = frame(&mut app, vec![]);
    let interval = app.history.preferences.scroll_interval_ms();
    click_button(&mut app, &frame, "加速");
    assert_eq!(app.history.preferences.scroll_interval_ms(), interval - 1);
    assert!(!app.reader.as_ref().unwrap().view.scrolling);
    for scrolling in [false, true] {
        app.reader.as_mut().unwrap().view.scrolling = scrolling;
        let output = frame(&mut app, vec![]);
        assert!(!output.shapes.iter().any(|s| matches!(
            &s.shape, egui::Shape::Text(t) if matches!(t.galley.text(), "上章" | "下章" | "上一章" | "下一章" | "规则" | "章节规则" | "全屏")
        )));
        let mut row = None;
        let mut previous_right = 0.;
        for label in crate::toolbar::Tool::ALL.map(|tool| tool.label(scrolling)) {
            let rect = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("工具栏缺少 {label}"));
            let center = *row.get_or_insert(rect.center().y);
            assert!((rect.center().y - center).abs() < 5., "{label} 换行");
            assert!(
                rect.left() >= previous_right,
                "{label} 顺序错误或与前一项重叠"
            );
            previous_right = rect.right();
            assert!(rect.right() <= WINDOW.x, "{label} 超出窗口 {rect:?}");
        }
    }
}

#[test]
fn slash_refocuses_the_existing_query_for_replacement() {
    let ctx = egui::Context::default();
    let mut app = reading("第1章 山海\n竹林\n".into());
    app.history.preferences.sidebar = false;
    press(&mut app, &ctx, Key::Slash, "/");
    press(&mut app, &ctx, Key::A, "竹林");
    press(&mut app, &ctx, Key::Enter, "");
    press(&mut app, &ctx, Key::Slash, "/");
    press(&mut app, &ctx, Key::M, "m");
    assert_eq!(app.input, "m");
    assert!(app.history.current().bookmarks.is_empty());
}

#[test]
fn clicking_the_current_chapter_keeps_the_reading_position() {
    let ctx = egui::Context::default();
    let mut app = reading(format!("第1章 山\n{}第2章 海\n正文", "竹林\n".repeat(50)));
    let frame = |app: &mut App, events| {
        ctx.run_ui(
            RawInput {
                events,
                ..Default::default()
            },
            |ui| app.sidebar(ui),
        )
    };
    let offset = "第1章 山\n竹林\n".len();
    app.reader.as_mut().unwrap().view.jump(offset);
    frame(&mut app, vec![]);
    click_button(&mut app, &frame, "第1章 山");
    assert_eq!(app.reader.as_ref().unwrap().view.position(), offset);
    click_button(&mut app, &frame, "第2章 海");
    assert_eq!(app.reader.as_ref().unwrap().chapter(), 1);
}

#[test]
fn chapter_shortcuts_preserve_the_open_sidebar_tab() {
    let ctx = egui::Context::default();
    let text = format!(
        "第1章 甲\n{}第2章 乙\n{}",
        "竹林\n".repeat(30),
        "山海\n".repeat(30)
    );
    let mut app = reading(text);
    press(&mut app, &ctx, Key::Slash, "/");
    press(&mut app, &ctx, Key::A, "竹林");
    press(&mut app, &ctx, Key::Enter, "");
    for _ in 0..2 {
        press(&mut app, &ctx, Key::CloseBracket, "]");
    }
    assert_eq!(app.reader.as_ref().unwrap().chapter(), 1);
    assert_eq!(app.tab, Tab::Matches);
    press(&mut app, &ctx, Key::Quote, "'");
    for _ in 0..2 {
        press(&mut app, &ctx, Key::OpenBracket, "[");
    }
    assert_eq!(app.reader.as_ref().unwrap().chapter(), 0);
    assert_eq!(app.tab, Tab::Marks);
}

#[test]
fn clearing_a_search_keeps_the_bar_open_for_a_new_query() {
    let ctx = egui::Context::default();
    let mut app = reading("第1章 风景\n山川\n".into());
    press(&mut app, &ctx, Key::Slash, "/");
    press(&mut app, &ctx, Key::A, "山川");
    press(&mut app, &ctx, Key::Enter, "");
    let frame = reader_frame(&ctx);
    let output = frame(&mut app, vec![]);
    assert!(output.shapes.iter().any(|s| matches!(
        &s.shape, egui::Shape::Text(t) if t.galley.text() == "找到 1 个结果"
    )));
    click_button(&mut app, &frame, "×");
    assert!(app.search_open);
    assert!(app.input.is_empty());
    assert!(app.reader.as_ref().unwrap().search.hits.is_empty());
    press(&mut app, &ctx, Key::M, "m");
    assert_eq!(app.input, "m");
    assert!(app.history.current().bookmarks.is_empty());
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
    let click = |app: &mut App, label: &str| click_button(app, &frame, label);
    frame(&mut app, vec![]);
    click(&mut app, "下一组");
    assert_eq!(app.reader.as_ref().unwrap().search.selected, 0);
    press(&mut app, &ctx, Key::G, "g");
    press(&mut app, &ctx, Key::G, "g");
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

fn key_down(app: &mut App, ctx: &egui::Context, key: Key, modifiers: egui::Modifiers) {
    let raw = RawInput {
        modifiers,
        events: vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }],
        ..Default::default()
    };
    let _ = ctx.run_ui(raw, |ui| app.frame(ui));
}

#[test]
fn welcome_supports_fullscreen_and_default_rule_shortcuts() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.history.default_rule = "^卷".into();
    key_down(&mut app, &ctx, Key::P, egui::Modifiers::COMMAND);
    assert!(app.fullscreen);
    key_down(&mut app, &ctx, Key::P, egui::Modifiers::COMMAND);
    assert!(app.fullscreen);
    press(&mut app, &ctx, Key::Escape, "");
    assert!(!app.fullscreen);
    key_down(&mut app, &ctx, Key::R, egui::Modifiers::COMMAND);
    assert_eq!(app.rule_edit.as_deref(), Some("^卷"));
    press(&mut app, &ctx, Key::A, "a");
    press(&mut app, &ctx, Key::Enter, "");
    assert_eq!(app.history.default_rule, "^卷a");
    assert!(app.history.recent.is_empty());
}

#[test]
fn holding_scroll_shortcut_does_not_toggle_it_off() {
    let ctx = egui::Context::default();
    let mut app = reading("河水\n".repeat(80));
    for _ in 0..2 {
        key_down(&mut app, &ctx, Key::F5, egui::Modifiers::NONE);
        assert!(app.reader.as_ref().unwrap().view.scrolling);
    }
}

#[test]
fn fullscreen_bookmark_list_requires_fresh_focus_to_delete() {
    let ctx = egui::Context::default();
    let mut app = reading("江面。\n".repeat(25));
    press(&mut app, &ctx, Key::Home, "");
    press(&mut app, &ctx, Key::M, "m");
    press(&mut app, &ctx, Key::Quote, "'");
    press(&mut app, &ctx, Key::F11, "");
    press(&mut app, &ctx, Key::Delete, "");
    assert_eq!(app.history.current().bookmarks, [0]);
    press(&mut app, &ctx, Key::Quote, "'");
    press(&mut app, &ctx, Key::Delete, "");
    assert!(app.fullscreen);
    assert!(app.history.current().bookmarks.is_empty());
}

#[test]
fn changing_rules_disarms_old_search_and_scroll_only_on_success() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("山川.txt");
    let text = "甲卷\n山川\n乙卷\n".to_owned() + &"日月\n".repeat(40);
    std::fs::write(&path, &text).unwrap();
    let mut app = App::default();
    app.open(&ctx, path.clone());
    finish_open(&mut app, &ctx);
    app.input = "山川".into();
    app.search();
    press(&mut app, &ctx, Key::F5, "");
    key_down(&mut app, &ctx, Key::R, egui::Modifiers::COMMAND);
    press(&mut app, &ctx, Key::OpenBracket, "[");
    press(&mut app, &ctx, Key::Enter, "");
    assert!(app.rule_edit.is_some());
    let reader = app.reader.as_ref().unwrap();
    assert!(reader.view.scrolling);
    assert_eq!(reader.search.hits.len(), 1);
    assert_eq!(app.history.default_rule, "");

    press(&mut app, &ctx, Key::Backspace, "");
    std::fs::write(path, format!("{text}丙卷\n星辰")).unwrap();
    press(&mut app, &ctx, Key::A, "^.卷");
    press(&mut app, &ctx, Key::Enter, "");
    finish_open(&mut app, &ctx);
    let reader = app.reader.as_ref().unwrap();
    assert!(app.rule_edit.is_none());
    assert_eq!(reader.book.chapters.len(), 3);
    assert!(reader.book.text.ends_with("星辰"));
    assert!(!reader.view.scrolling);
    assert!(reader.search.hits.is_empty());
    assert_eq!(app.history.default_rule, "^.卷");
    assert_eq!(app.history.current().rule, "^.卷");
}

#[test]
fn inline_typography_preserves_saved_values_between_steps() {
    let mut app = App::default();
    app.history.preferences.font_size = 41.5;
    app.history.preferences.letter_spacing = 0.75;
    app.history.preferences.line_spacing = 1.25;
    let ctx = egui::Context::default();
    let _ = ctx.run_ui(Default::default(), |ui| app.frame(ui));
    let prefs = &app.history.preferences;
    assert_eq!(prefs.font_size, 41.5);
    assert_eq!(prefs.letter_spacing, 0.75);
    assert_eq!(prefs.line_spacing, 1.25);
    assert!(prefs.fixed_width.is_none());
}

#[test]
fn window_commands_are_active_while_typing_a_search() {
    let ctx = egui::Context::default();
    let mut app = reading("山川\n".repeat(50));
    press(&mut app, &ctx, Key::Slash, "/");
    press(&mut app, &ctx, Key::M, "m");
    assert_eq!(app.input, "m");
    assert!(app.history.current().bookmarks.is_empty());
    press(&mut app, &ctx, Key::F5, "");
    assert!(app.reader.as_ref().unwrap().view.scrolling);
    let theme = app.history.preferences.theme;
    key_down(&mut app, &ctx, Key::T, egui::Modifiers::COMMAND);
    assert_eq!(app.history.preferences.theme, theme.next());
    key_down(&mut app, &ctx, Key::P, egui::Modifiers::COMMAND);
    assert!(app.fullscreen && !app.search_open);
    assert_eq!(app.input, "m");
}

#[test]
fn unfinished_jump_does_not_trigger_another_shortcut() {
    let ctx = egui::Context::default();
    let mut app = reading("第1章 河岸\n".to_owned() + &"小船。\n".repeat(40) + "第2章 风声\n");
    press(&mut app, &ctx, Key::End, "");
    let last = app.reader.as_ref().unwrap().view.position();
    assert!(last > 0);
    press(&mut app, &ctx, Key::G, "g");
    press(&mut app, &ctx, Key::M, "m");
    assert!(app.history.current().bookmarks.is_empty());
    press(&mut app, &ctx, Key::G, "g");
    assert_eq!(app.reader.as_ref().unwrap().view.position(), last);
    press(&mut app, &ctx, Key::G, "g");
    assert_eq!(app.reader.as_ref().unwrap().view.position(), 0);
    key_down(&mut app, &ctx, Key::M, egui::Modifiers::SHIFT);
    assert!(app.history.current().bookmarks.is_empty());
}

#[test]
fn narrow_toolbar_switches_every_command_at_once() {
    use crate::toolbar::{MIN_HEIGHT, MIN_WIDTH, Tool};
    let ctx = egui::Context::default();
    let mut app = reading("第1章 风景\n山川\n".into());
    for width in [MIN_WIDTH, 1024, MIN_WIDTH] {
        let frame = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width as f32, MIN_HEIGHT as f32),
                )),
                ..Default::default()
            },
            |ui| app.toolbar(ui),
        );
        let mut icons = 0;
        let mut labels = 0;
        for shape in &frame.shapes {
            match &shape.shape {
                egui::Shape::Text(t)
                    if Tool::ALL
                        .iter()
                        .any(|tool| t.galley.text() == tool.label(false)) =>
                {
                    labels += 1
                }
                _ => {}
            }
        }
        for primitive in ctx.tessellate(frame.shapes, frame.pixels_per_point) {
            if let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive
                && mesh.texture_id != egui::TextureId::default()
            {
                icons += 1;
                assert!(mesh.calc_bounds().right() <= width as f32);
            }
        }
        assert_eq!(
            (icons, labels),
            if width == MIN_WIDTH { (18, 0) } else { (0, 18) }
        );
    }
}

#[test]
fn recent_popup_keeps_reader_position_and_consumes_escape() {
    let ctx = egui::Context::default();
    crate::appearance::setup(&ctx);
    let mut app = reading("第1章 远山\n清晨\n".repeat(40));
    app.history.preferences.sidebar = false;
    let frame = reader_frame(&ctx);
    frame(&mut app, vec![]);
    click_button(&mut app, &frame, "最近");
    frame(&mut app, vec![]);
    assert!(egui::Popup::is_any_open(&ctx));
    let position = app.reader.as_ref().unwrap().view.position();
    press(&mut app, &ctx, Key::M, "m");
    press(&mut app, &ctx, Key::Escape, "");
    assert!(!egui::Popup::is_any_open(&ctx));
    assert!(!app.history.preferences.sidebar);
    assert_eq!(app.reader.as_ref().unwrap().view.position(), position);
    assert!(app.history.current().bookmarks.is_empty());
}

#[test]
fn busy_messages_keep_the_reading_area_and_keyboard_focus() {
    let ctx = egui::Context::default();
    let mut app = reading("夜航\n".repeat(50_000));
    for fullscreen in [false, true] {
        app.fullscreen = fullscreen;
        app.focus_search = true;
        let draw = |app: &mut App| {
            let mut area = Rect::NOTHING;
            let output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, WINDOW)),
                    ..Default::default()
                },
                |ui| {
                    app.toolbar(ui);
                    app.notifications(ui);
                    if !app.fullscreen {
                        app.status(ui);
                    }
                    area = ui.available_rect_before_wrap();
                },
            );
            let busy = output.shapes.iter().any(|s| {
                matches!(
                    &s.shape, egui::Shape::Text(t) if t.galley.text() == "正在查找…"
                )
            });
            (area, busy)
        };
        let _ = draw(&mut app);
        let (before, _) = draw(&mut app);
        let focus = ctx.memory(|m| m.focused());
        assert!(focus.is_some() && ctx.text_edit_focused());
        app.input = "夜".into();
        app.search();
        assert!(app.searches.busy());
        let _ = draw(&mut app);
        assert_eq!(draw(&mut app), (before, true));
        assert_eq!(ctx.memory(|m| m.focused()), focus);
        app.input.clear();
        app.search();
        assert_eq!(draw(&mut app), (before, false));
    }
}

#[test]
fn font_popup_filters_without_triggering_reading_shortcuts() {
    let ctx = egui::Context::default();
    let mut app = reading("夜航".into());
    let frame = reader_frame(&ctx);
    let _ = frame(&mut app, vec![]);
    click_button(&mut app, &frame, "设置字体");
    let _ = frame(&mut app, vec![]);
    press(&mut app, &ctx, Key::M, "m");
    let _ = frame(&mut app, vec![Event::Text("issing-font-999999".into())]);
    let filtered = frame(&mut app, vec![]);
    assert!(filtered.shapes.iter().any(|s| matches!(
        &s.shape, egui::Shape::Text(t) if t.galley.text() == "未找到字体"
    )));
    press(&mut app, &ctx, Key::Escape, "");
    assert!(!egui::Popup::is_any_open(&ctx));
    assert!(app.history.preferences.font_family.is_empty());
    let Some(name) = crate::appearance::font_names().first() else {
        return;
    };
    click_button(&mut app, &frame, "设置字体");
    let _ = frame(&mut app, vec![]);
    let _ = frame(&mut app, vec![Event::Text(name.to_lowercase())]);
    press(&mut app, &ctx, Key::Enter, "");
    assert_eq!(&app.history.preferences.font_family, name);
    assert!(!egui::Popup::is_any_open(&ctx));
    assert!(app.history.current().bookmarks.is_empty());
    assert!(app.input.is_empty());
}

#[test]
fn manual_navigation_pauses_automatic_scrolling() {
    let ctx = egui::Context::default();
    let mut app = reading("山川夜航\n".repeat(200));
    let frame = reader_frame(&ctx);
    let _ = frame(&mut app, vec![]);
    for key in [Key::ArrowDown, Key::PageDown, Key::Home] {
        press(&mut app, &ctx, Key::F5, "");
        assert!(app.reader.as_ref().unwrap().view.scrolling);
        press(&mut app, &ctx, key, "");
        assert!(!app.reader.as_ref().unwrap().view.scrolling);
    }
    press(&mut app, &ctx, Key::F5, "");
    let _ = frame(
        &mut app,
        vec![
            Event::PointerMoved(egui::pos2(550., 280.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                delta: egui::vec2(0., -24.),
                modifiers: Default::default(),
            },
        ],
    );
    assert!(!app.reader.as_ref().unwrap().view.scrolling);
}

#[test]
fn undo_is_reserved_for_text_edits_while_typing() {
    let ctx = egui::Context::default();
    let mut app = reading("山水\n".repeat(100));
    let _ = reader_frame(&ctx)(&mut app, vec![]);
    press(&mut app, &ctx, Key::M, "m");
    press(&mut app, &ctx, Key::M, "m");
    assert!(app.history.current().bookmarks.is_empty());
    press(&mut app, &ctx, Key::Slash, "/");
    press(&mut app, &ctx, Key::A, "a");
    key_down(&mut app, &ctx, Key::Z, egui::Modifiers::COMMAND);
    assert!(app.history.current().bookmarks.is_empty());
    press(&mut app, &ctx, Key::Escape, "");
    key_down(&mut app, &ctx, Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(app.history.current().bookmarks, [0]);
}
