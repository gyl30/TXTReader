use super::*;

#[path = "seeds.rs"]
mod seeds;

#[test]
fn pixel_steps_and_page_turns_preserve_the_visible_position() {
    let ctx = egui::Context::default();
    for (seed, mut rng) in seeds::cases() {
        let mut prefs = Preferences::default();
        prefs.font_size = rng.u16(12..=65) as f32;
        prefs.line_spacing = rng.u16(10..=28) as f32 / 10.;
        prefs.letter_spacing = rng.u16(0..=6) as f32;
        let width = rng.u16(48..=640) as f32;
        let height = rng.u16(140..=700) as f32;
        let total = rng.u16(75..=680);
        // Begin on the last short paragraph before a block of mixed wrapped and single lines.
        let mut text = "\n".repeat(4092);
        let start = text.len();
        text.push_str("甲\n");
        for _ in 0..90 {
            text.push_str(&"Aa 🌉".repeat(rng.usize(1..=4)));
            text.push('\n');
        }
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let frame_at = |v: &mut Viewport, height| {
                let page = v.layout(ui, &text, &[], &prefs, width, height);
                let line = v.top_line();
                let y = page.iter().find_map(|block| {
                    block.lines.iter().position(|r| r == &line)
                        .map(|i| block.y as f32 + block.galley.rows[i].min_y())
                }).unwrap();
                (line, y)
            };
            let frame = |v: &mut Viewport| frame_at(v, height);
            let mut direct = Viewport::new(&text, start);
            let before = frame(&mut direct);
            direct.scroll(total as f32);
            let after = frame(&mut direct);
            let mut stepped = Viewport::new(&text, start);
            frame(&mut stepped);
            let mut left = total;
            while left > 0 {
                let step = rng.u16(1..=left.min(90));
                stepped.scroll(step as f32);
                frame(&mut stepped);
                left -= step;
            }
            let check = |expected: &(Range<usize>, f32), actual: (Range<usize>, f32), phase: &str| {
                assert!(expected.0 == actual.0 && (expected.1 - actual.1).abs() < 0.1,
                    "seed={seed} phase={phase} width={width} height={height} expected={expected:?} actual={actual:?}");
            };
            check(&after, frame(&mut stepped), "steps");
            check(&after, frame_at(&mut stepped, height + 137.), "taller");
            check(&after, frame(&mut stepped), "restore");
            stepped.scroll(-(total as f32));
            check(&before, frame(&mut stepped), "reverse");
            for (pages, phase) in [(1., "page"), (0.5, "half-page")] {
                let mut expected = Viewport::new(&text, start);
                expected.scroll(total as f32 + (height * pages).round());
                direct.scroll_pages(pages);
                check(&frame(&mut expected), frame(&mut direct), phase);
                direct.scroll_pages(-pages);
                check(&after, frame(&mut direct), phase);
            }
        });
    }
}

#[test]
fn reversing_keyboard_scroll_restores_the_top_line_across_headings() {
    let ctx = egui::Context::default();
    let text = (1..=48)
        .map(|i| format!("第{i}章 夜航\n\n　风从河面吹来。\n船尾的灯亮了。🌉\n岸边有人招手。\n"))
        .collect::<String>();
    let chapters = crate::book::chapters(&text, "").unwrap();
    for (seed, mut rng) in seeds::cases() {
        let mut prefs = Preferences::default();
        prefs.font_size = rng.u16(12..=65) as f32;
        prefs.line_spacing = rng.u16(10..=28) as f32 / 10.;
        let width = rng.u16(130..=900) as f32;
        let height = rng.u16(160..=640) as f32;
        let offset = chapters[rng.usize(0..32)].offset;
        let steps = rng.usize(1..=24);
        let distance = prefs.line_height().round();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut view = Viewport::new(&text, offset);
            view.layout(ui, &text, &chapters, &prefs, width, height);
            let before = view.top_line();
            for delta in [distance, -distance] {
                for _ in 0..steps {
                    view.scroll(delta);
                    view.layout(ui, &text, &chapters, &prefs, width, height);
                }
            }
            assert_eq!(
                view.top_line(),
                before,
                "seed={seed} steps={steps} distance={distance} pixels={}",
                view.pixels
            );
        });
    }
}

#[test]
fn heading_layout_ignores_padding_after_the_first_chapter() {
    let ctx = egui::Context::default();
    for (seed, mut rng) in seeds::cases() {
        let mut prefs = Preferences::default();
        prefs.font_size = rng.u16(12..=52) as f32;
        let width = rng.u16(380..=900) as f32;
        let pad = rng.choice(["　", "  ", "\t", "　 \t"]).unwrap();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let heading = |prefix: &str| {
                let text = format!("第1章 夜航\n江面。\n{prefix}第2章 天明\n归来。\n");
                let chapters = crate::book::chapters(&text, "").unwrap();
                assert_eq!(chapters.len(), 2, "seed={seed}");
                let mut view = Viewport::new(&text, 0);
                let page = view.layout(ui, &text, &chapters, &prefs, width, 900.);
                let block = &page[0];
                let index = block
                    .lines
                    .iter()
                    .position(|r| text[r.clone()].starts_with("第2章"))
                    .unwrap();
                block.galley.rows[index].pos
            };
            assert_eq!(heading(""), heading(pad), "seed={seed} pad={pad:?}");
        });
    }
}
