use super::*;

#[test]
fn redraw_matches_a_fresh_view_after_layout_and_font_changes() {
    let text = "第一章 夜航\n  A boat on the river.\n\n水面上有一叶小舟。\n".repeat(12);
    let book = document(&text);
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
                view.show(ui, &book, &prefs, &search, &[]);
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

#[test]
fn scrolled_highlights_and_selection_match_the_full_page_crop() {
    let query = "月光在水面上摇曳，船身摇晃，河岸的灯火渐渐远去。";
    let text = format!("　{query}　\n\n").repeat(24);
    let book = document(&text);
    let ctx = egui::Context::default();
    let mut search = Search::find(&text, query);
    search.selected = 1;
    let mut prefs = Preferences::default();
    prefs.font_size = 38.;
    prefs.line_spacing = 1.;
    let height = 135.;
    for selected in [false, true] {
        let draw = |offset: f32, height: f32| {
            let mut view = Viewport::new(&text, 0);
            if selected {
                view.selection = Some((0, text.len()));
            }
            view.scroll(offset);
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(205., height))),
                ..Default::default()
            };
            ctx.run_ui(raw, |ui| {
                view.show(ui, &book, &prefs, &search, &[]);
            })
            .shapes
            .into_iter()
            .filter_map(|shape| {
                let egui::Shape::Rect(r) = shape.shape else {
                    return None;
                };
                Some((r.rect, r.fill))
            })
            .collect::<Vec<_>>()
        };
        let full = draw(0., 20_000.);
        assert!(full.len() > search.hits.len());
        for offset in [0., 29.75, 103.5, 209., 377.5, 611.] {
            let crop = |(rect, _): &(Rect, Color32)| rect.bottom() > 0. && rect.top() < height;
            let expected: Vec<_> = full
                .iter()
                .map(|(r, color)| (r.translate(egui::vec2(0., -offset)), *color))
                .filter(crop)
                .collect();
            let actual: Vec<_> = draw(offset, height).into_iter().filter(crop).collect();
            assert!(!expected.is_empty());
            assert_eq!(actual, expected, "selected={selected} offset={offset}");
        }
    }
}
