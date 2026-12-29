use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, Visuals};
use fontdb::{Database, Family, ID, Query, Weight};

use std::sync::LazyLock;

static DATABASE: LazyLock<Database> = LazyLock::new(|| {
    let mut db = Database::new();
    db.load_system_fonts();
    db
});

pub fn font_names() -> &'static [String] {
    static FAMILIES: LazyLock<Vec<String>> = LazyLock::new(|| {
        let mut names: Vec<_> = DATABASE
            .faces()
            .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    });
    &FAMILIES
}

fn face(families: &[Family<'_>], weight: Weight) -> Option<ID> {
    DATABASE.query(&Query {
        families,
        weight,
        ..Default::default()
    })
}

fn load(id: ID) -> Option<FontData> {
    DATABASE.with_face_data(id, |data, index| {
        let mut font = FontData::from_owned(data.to_vec());
        font.index = index;
        font
    })
}

fn default_face(weight: Weight) -> Option<ID> {
    let names = [
        "Microsoft YaHei",
        "Microsoft YaHei UI",
        "PingFang SC",
        "Noto Sans CJK SC",
        "Source Han Sans SC",
        "Source Han Sans CN",
        "Noto Sans SC",
        "WenQuanYi Micro Hei",
        "SimHei",
        "SimSun",
        "Noto Serif CJK SC",
        "Noto Sans CJK JP",
    ];

    face(&names.map(Family::Name), weight)
}

static CJK: LazyLock<Option<ID>> = LazyLock::new(|| default_face(Weight::NORMAL));
static LIGHT: LazyLock<Option<ID>> = LazyLock::new(|| default_face(Weight::LIGHT));

fn font_data(id: ID) -> Option<FontData> {
    static REGULAR_DATA: LazyLock<Option<FontData>> = LazyLock::new(|| CJK.and_then(load));
    static LIGHT_DATA: LazyLock<Option<FontData>> = LazyLock::new(|| LIGHT.and_then(load));
    let cached = if Some(id) == *CJK {
        REGULAR_DATA.as_ref()?
    } else if Some(id) == *LIGHT {
        LIGHT_DATA.as_ref()?
    } else {
        return load(id);
    };
    // epaint clones owned font bytes when constructing each FontFace.
    let mut font = FontData::from_static(&cached.font);
    font.index = cached.index;
    Some(font)
}

pub fn preload_fonts() {
    let _ = CJK.and_then(font_data);
}

pub fn install_fonts(ctx: &egui::Context, selected: &str) {
    let mut fonts = FontDefinitions::default();
    if let Some(font) = CJK.and_then(font_data) {
        fonts.font_data.insert("CJK".into(), font.into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push("CJK".into());
        }
    }
    let mut heading = fonts.families[&FontFamily::Proportional].clone();
    // Use the same primary family for both weights so their ascent and baselines agree.
    if let Some(index) = heading.iter().position(|face| face == "CJK") {
        heading.rotate_left(index);
    }

    let requested = [Family::Name(selected)];
    let normal = if selected.is_empty() {
        *CJK
    } else {
        face(&requested, Weight::NORMAL)
    };
    if normal != *CJK
        && let Some(font) = normal.and_then(font_data)
    {
        fonts.font_data.insert("Selected".into(), font.into());
        heading.insert(0, "Selected".into());
    }
    let mut reading = heading.clone();
    let light = if selected.is_empty() {
        *LIGHT
    } else {
        face(&requested, Weight::LIGHT)
    };
    if light != normal
        && let Some(font) = light.and_then(font_data)
    {
        fonts.font_data.insert("Light".into(), font.into());
        reading.insert(0, "Light".into());
    }
    fonts
        .families
        .insert(FontFamily::Name("Heading".into()), heading);
    fonts
        .families
        .insert(FontFamily::Name("Reading".into()), reading);
    ctx.set_fonts(fonts);
}

pub fn setup(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        for font in style.text_styles.values_mut() {
            font.size += 2.0;
        }
        style.spacing.button_padding = egui::vec2(9., 5.);
        style.spacing.item_spacing = egui::vec2(7., 6.);
        style.spacing.interact_size.y = 28.;
    });
}

pub fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub fn theme(ctx: &egui::Context, theme: txtreader_core::theme::Theme) -> egui::TextureHandle {
    use txtreader_core::theme::Theme;
    let p = theme.palette();
    let scheme = if theme == Theme::Dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    let mut visuals = if theme == Theme::Dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let radius = match theme {
        Theme::Xp => 2,
        Theme::MacOs => 6,
        _ => 3,
    };
    visuals.window_corner_radius = egui::CornerRadius::same(radius);
    visuals.menu_corner_radius = egui::CornerRadius::same(radius);
    visuals.panel_fill = rgb(p.window);
    visuals.window_fill = rgb(p.window);
    visuals.extreme_bg_color = rgb(p.base);
    visuals.faint_bg_color = rgb(p.hover);
    visuals.override_text_color = Some(rgb(p.text));
    visuals.selection.bg_fill = rgb(p.selected);
    visuals.selection.stroke.color = rgb(p.accent);
    visuals.hyperlink_color = rgb(p.accent);
    let border = egui::Stroke::new(1., rgb(p.border));
    visuals.window_stroke = border;
    for (widget, fill, stroke) in [
        (&mut visuals.widgets.noninteractive, p.window, border),
        (&mut visuals.widgets.inactive, p.base, border),
        (
            &mut visuals.widgets.hovered,
            p.hover,
            egui::Stroke::new(
                1.,
                rgb(if theme == Theme::Xp {
                    0xe5971e
                } else {
                    p.accent
                }),
            ),
        ),
        (
            &mut visuals.widgets.active,
            p.selected,
            egui::Stroke::new(1., rgb(p.accent)),
        ),
        (&mut visuals.widgets.open, p.selected, border),
    ] {
        widget.bg_fill = rgb(fill);
        widget.weak_bg_fill = rgb(fill);
        widget.fg_stroke.color = rgb(p.text);
        widget.bg_stroke = stroke;
        widget.corner_radius = egui::CornerRadius::same(radius);
    }
    ctx.set_theme(scheme);
    ctx.set_visuals_of(scheme, visuals);
    let rgba = theme.app_icon();
    ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(
        egui::IconData {
            rgba: rgba.to_vec(),
            width: 32,
            height: 32,
        }
        .into(),
    )));
    ctx.load_texture(
        "reader-icon",
        egui::ColorImage::from_rgba_unmultiplied([32, 32], rgba),
        egui::TextureOptions::LINEAR,
    )
}
