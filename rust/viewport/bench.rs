use super::*;
use std::time::{Duration, Instant};

#[test]
#[ignore = "release viewport benchmark"]
fn scroll_and_redraw() {
    let mut text = String::new();
    for chapter in 1..=30 {
        text.push_str(&format!("第{chapter}章 夜航\n"));
        for line in 1..=50 {
            text.push_str(&format!(
                "　{line}. The moon rose above the river. A boat moved slowly along the bank.\n"
            ));
        }
    }
    let ctx = egui::Context::default();
    let mut prefs = Preferences::default();
    prefs.font_size = 24.;
    let book = document(&text);
    let mut view = Viewport::new(&text, 0);
    let mut previous = Vec::new();
    for (mode, frames, step, query) in [
        ("warmup", 8, 0., ""),
        ("redraw", 400, 0., ""),
        ("scroll", 800, 20., ""),
        ("highlight", 800, 20., "e"),
    ] {
        view.jump(0);
        let search = Search::find(&text, query);
        let mut layout = Duration::ZERO;
        let mut samples = Vec::with_capacity(frames);
        let (mut blocks, mut rows, mut rebuilt) = (0, 0, 0);
        let (mut marks, mut visible) = (0, 0);
        let mut checksum = 0;
        for _ in 0..frames {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900., 720.))),
                ..Default::default()
            };
            let start = Instant::now();
            view.scroll(step);
            let out = ctx.run_ui(raw, |ui| {
                let before = Instant::now();
                view.show(ui, &book, &prefs, &search, &[]);
                layout += before.elapsed();
            });
            let frame = start.elapsed();
            let current: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Rect(r) = &shape.shape {
                        marks += 1;
                        if r.rect.intersect(shape.clip_rect).is_positive() {
                            visible += 1;
                        }
                    }
                    let egui::Shape::Text(t) = &shape.shape else {
                        return None;
                    };
                    rows += t.galley.rows.len();
                    if !previous.iter().any(|prev| Arc::ptr_eq(prev, &t.galley)) {
                        rebuilt += 1;
                    }
                    Some(Arc::clone(&t.galley))
                })
                .collect();
            blocks += current.len();
            previous = current;
            let tessellate = Instant::now();
            let primitives = ctx.tessellate(out.shapes, out.pixels_per_point);
            samples.push(frame + tessellate.elapsed());
            assert!(!primitives.is_empty() && !previous.is_empty());
            assert!(!view.at_end() && !text[view.top_line()].is_empty());
            checksum += view.position();
        }
        assert_eq!(checksum == 0, step == 0.);
        assert_eq!(visible == 0, query.is_empty());
        let total: Duration = samples.iter().sum();
        samples.sort_unstable();
        let percentile = |n: usize| samples[(n * frames).div_ceil(100) - 1].as_nanos();
        println!(
            "viewport mode={mode} frames={frames} show_us={} total_us={} p95_ns={} p99_ns={} blocks={blocks} rows={rows} rebuilt={rebuilt} marks={marks} visible={visible} checksum={checksum} end={}",
            layout.as_micros(),
            total.as_micros(),
            percentile(95),
            percentile(99),
            view.position()
        );
    }
}
