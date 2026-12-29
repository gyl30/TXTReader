use super::*;
use egui::{Event, PointerButton};

#[test]
fn progress_hover_and_drag_use_the_same_unicode_position() {
    let first = "第1章 夜航\n".to_owned() + &"春🌉秋\n".repeat(80);
    let text = format!("{first}第2章 归航\n{}", "ABCD\n".repeat(80));
    let book = document(&text);
    let ctx = egui::Context::default();
    let prefs = Preferences::default();
    let search = Search::default();
    let mut view = Viewport::new(&text, 0);
    let draw = |view: &mut Viewport, events| {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600., 400.))),
            events,
            ..Default::default()
        };
        ctx.run_ui(raw, |ui| {
            view.show(ui, &book, &prefs, &search, &[]);
        })
        .shapes
        .into_iter()
        .find_map(|shape| match shape.shape {
            egui::Shape::Text(t) if t.galley.text().contains('%') => {
                assert!(!t.galley.elided, "短标题应完整显示");
                Some(t.galley.text().to_owned())
            }
            _ => None,
        })
    };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let middle = pos2(592., 200.);
    let start = pos2(592., 2.);
    let end = pos2(592., 398.);
    draw(&mut view, vec![]);
    draw(&mut view, vec![Event::PointerMoved(middle)]);
    let preview = draw(&mut view, vec![]).expect("悬停应显示目标进度");
    assert!(
        preview.contains("50.00%") && preview.contains("第2章 归航"),
        "{preview}"
    );
    assert_eq!(view.position(), 0);

    draw(
        &mut view,
        vec![Event::PointerMoved(start), button(start, true)],
    );
    let target = draw(&mut view, vec![Event::PointerMoved(middle)]);
    assert_eq!(target, Some(preview));
    assert_eq!(view.position(), first.len());
    let tail = draw(&mut view, vec![Event::PointerMoved(end)]).unwrap();
    assert!(tail.contains("100.00%") && tail.contains("第2章 归航"));
    assert!(view.at_end());
    draw(&mut view, vec![button(end, false)]);
    assert_eq!(
        draw(&mut view, vec![Event::PointerMoved(pos2(200., 200.))]),
        None
    );
}

#[test]
fn progress_tracks_the_exact_target_even_inside_a_wrapped_line() {
    let book = document(&"abcdefg山水".repeat(300));
    let mut view = Viewport::new(&book.text, 0);
    let ctx = egui::Context::default();
    let mut jump = |at| {
        view.jump(at);
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            view.show(ui, &book, &Preferences::default(), &Search::default(), &[]);
        });
        view.progress(&book)
    };
    assert_eq!(jump(0), 0.);
    let target = book.offset_at(0.501);
    assert_eq!(jump(target), book.percent(target));
    assert_eq!(jump(book.text.len()), 100.);
}
