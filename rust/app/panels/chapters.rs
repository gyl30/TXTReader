use super::*;
use crate::reader::Reader;
use egui::{Event, RawInput, Rect, TouchPhase};
use txtreader_core::Action;

fn wheel(delta: f32) -> Vec<Event> {
    let mut events = vec![Event::PointerMoved(egui::pos2(90., 110.))];
    for phase in [TouchPhase::Start, TouchPhase::Move] {
        events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., delta),
            phase,
            modifiers: Default::default(),
        });
    }
    events
}

#[test]
fn chapter_list_follows_reading_until_the_user_browses_elsewhere() {
    let text: String = (1..=90).map(|n| format!("第{n}章 夜航\n正文\n")).collect();
    let mut app = App::default();
    app.history.open("夜航.txt".into(), &text, String::new());
    app.reader = Some(Reader::new(
        book::Book {
            chapters: book::chapters(&text, "").unwrap(),
            text,
            encoding: "UTF-8",
        },
        0,
    ));
    let ctx = egui::Context::default();
    let frame = |app: &mut App, height, events| {
        let output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(720., height),
                )),
                events,
                ..Default::default()
            },
            |ui| app.sidebar(ui),
        );
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if s.clip_rect.contains_rect(t.visual_bounding_rect()) => {
                    Some(t.galley.text().to_owned())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let visible = |app: &mut App| frame(app, 430., vec![]);
    visible(&mut app);
    let first = visible(&mut app);
    assert!(first.iter().any(|s| s == "第1章 夜航"), "{first:?}");
    app.reader.as_mut().unwrap().change_chapter(1);
    assert_eq!(visible(&mut app), first);
    frame(&mut app, 430., wheel(-5000.));
    let browsing = visible(&mut app);
    assert!(browsing.iter().any(|s| s == "第90章 夜航"), "{browsing:?}");
    app.reader.as_mut().unwrap().change_chapter(1);
    assert_eq!(visible(&mut app), browsing);

    frame(&mut app, 430., wheel(5000.));
    assert_eq!(visible(&mut app), first);
    app.reader.as_mut().unwrap().change_chapter(28);
    let next = visible(&mut app);
    assert!(next.iter().any(|s| s == "第31章 夜航"), "{next:?}");
    let resized = frame(&mut app, 250., vec![]);
    assert!(resized.iter().any(|s| s == "第31章 夜航"), "{resized:?}");
    app.reader.as_mut().unwrap().change_chapter(-30);
    assert_eq!(visible(&mut app), first);

    // A scroll gesture in the list takes precedence over simultaneous reading progress.
    app.reader.as_mut().unwrap().change_chapter(30);
    frame(&mut app, 430., wheel(-90.));
    let manual = visible(&mut app);
    assert!(manual.iter().any(|s| s == "第4章 夜航"), "{manual:?}");
    app.activate(Action::ToggleSidebar);
    app.activate(Action::ToggleSidebar);
    let reopened = visible(&mut app);
    assert!(reopened.iter().any(|s| s == "第31章 夜航"), "{reopened:?}");
}
