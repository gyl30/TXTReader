//! Register a system face once, keeping the theme's Latin, Chinese and emoji fallbacks.
use fontdb::{Database, Family, Query};
use makepad_widgets::{
    Align, Cx, DrawText,
    makepad_draw::text::{
        font::FontId,
        font_face::FontFace,
        font_family::FontFamilyId,
        fonts::Fonts,
        layouter::{BorrowedLayoutParams, LaidoutText, LayoutOptions, Span, Style},
        loader::{FontDefinition, FontFamilyDefinition},
    },
};
use std::{cell::RefCell, rc::Rc, sync::LazyLock};

static DATABASE: LazyLock<Database> = LazyLock::new(|| {
    let mut db = Database::new();
    db.load_system_fonts();
    db
});

fn face(name: &str) -> Option<fontdb::ID> {
    DATABASE.query(&Query {
        families: &[Family::Name(name)],
        ..Default::default()
    })
}

static DEFAULT_FAMILY: LazyLock<&'static str> = LazyLock::new(|| {
    [
        "Microsoft YaHei",
        "PingFang SC",
        "Noto Sans CJK SC",
        "Source Han Sans SC",
        "WenQuanYi Micro Hei",
    ]
    .into_iter()
    .find(|name| face(name).is_some())
    .unwrap_or_default()
});

pub fn available(name: &str) -> bool {
    name.is_empty() || face(name).is_some()
}

fn register(cx: &mut Cx, draw: &DrawText, name: &str) -> Option<FontFamilyId> {
    let family = FontFamilyId::from(name);
    let fonts = cx.get_global::<Rc<RefCell<Fonts>>>().clone();
    if !fonts.borrow().is_font_family_known(family) {
        let id = face(name)?;
        let (data, index) =
            DATABASE.with_face_data(id, |bytes, index| (Rc::new(bytes.to_vec()), index))?;
        // Makepad expects definition data to be parseable when the first glyph is loaded.
        FontFace::from_data_and_index(data.clone(), index)?;
        let font = FontId::from(name);
        let mut font_ids = vec![font];
        let fallback = draw.layout(cx, 0., 0., None, false, Align::default(), "A中😀");
        for glyph in fallback.rows.iter().flat_map(|r| &r.glyphs) {
            let id = glyph.font.id();
            if !font_ids.contains(&id) {
                font_ids.push(id);
            }
        }
        let mut fonts = fonts.borrow_mut();
        fonts.define_font(
            font,
            FontDefinition {
                data,
                index,
                ascender_fudge_in_ems: 0.,
                descender_fudge_in_ems: 0.,
            },
        );
        fonts.define_font_family(family, FontFamilyDefinition { font_ids });
    }
    Some(family)
}

pub fn layout(cx: &mut Cx, draw: &DrawText, name: &str, text: &str, width: f32) -> Rc<LaidoutText> {
    let name = if name.is_empty() {
        *DEFAULT_FAMILY
    } else {
        name
    };
    if !name.is_empty()
        && let Some(font_family_id) = register(cx, draw, name)
    {
        return cx
            .get_global::<Rc<RefCell<Fonts>>>()
            .borrow_mut()
            .get_or_layout(BorrowedLayoutParams {
                text,
                spans: &[Span {
                    style: Style {
                        font_family_id,
                        font_size_in_pts: draw.text_style.font_size,
                        color: None,
                    },
                    len: text.len(),
                }],
                options: LayoutOptions {
                    max_width_in_lpxs: Some(width),
                    wrap: true,
                    line_spacing_scale: draw.text_style.line_spacing,
                    ..Default::default()
                },
            });
    }
    draw.layout(cx, 0., 0., Some(width), true, Align::default(), text)
}
