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
            let frame = |v: &mut Viewport| {
                let page = v.layout(ui, &text, &[], &prefs, width, height);
                let line = v.top_line();
                let y = page.iter().find_map(|block| {
                    block.lines.iter().position(|r| r == &line)
                        .map(|i| block.y + block.galley.rows[i].min_y())
                }).unwrap();
                (line, y)
            };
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
            stepped.scroll(-(total as f32));
            check(&before, frame(&mut stepped), "reverse");
            for (pages, phase) in [(1., "page"), (0.5, "half-page")] {
                direct.scroll_pages(pages);
                frame(&mut direct);
                direct.scroll_pages(-pages);
                check(&after, frame(&mut direct), phase);
            }
        });
    }
}
