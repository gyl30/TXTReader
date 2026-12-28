use super::*;

#[test]
fn redraw_matches_a_fresh_view_after_layout_and_font_changes() {
    let text = "第一章 夜航\n  A boat on the river.\n\n水面上有一叶小舟。\n".repeat(12);
    let chapters = crate::book::chapters(&text, "").unwrap();
    let ctx = egui::Context::default();
    let mut view = Viewport::new(&text, 0);
    let mut prefs = Preferences::default();
    prefs.font_size = 20.;
    let mut width = 490.;
    let mut max_texture_side = 4096;
    let mut ppp = 1.;
    let mut search = Search::default();
    for step in 0..11 {
        match step {
            0 => (),
            1 => search = Search::find(&text, "boat"),
            2 => width = 305.,
            3 => prefs.letter_spacing += 2.,
            4 => prefs.line_spacing += 0.5,
            5 => prefs.font_size += 4.,
            6 => prefs.theme = txtreader_core::theme::Theme::Dark,
            7 => ctx.set_visuals(egui::Visuals::light()),
            8 => ppp = 1.5,
            9 => max_texture_side = 2048,
            _ => {
                let mut fonts = egui::FontDefinitions::default();
                let monospace = fonts.families[&egui::FontFamily::Monospace].clone();
                fonts
                    .families
                    .insert(egui::FontFamily::Proportional, monospace);
                ctx.set_fonts(fonts);
            }
        }
        let draw = |view: &mut Viewport| {
            let mut raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 280.))),
                max_texture_side: Some(max_texture_side),
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(ppp);
            ctx.run_ui(raw, |ui| {
                view.show(ui, &text, &chapters, &prefs, &search, &[]);
            })
            .shapes
        };
        let actual = draw(&mut view);
        let expected = draw(&mut Viewport::new(&text, 0));
        assert!(
            !actual.is_empty() && actual == expected,
            "redraw step {step}"
        );
    }
}
