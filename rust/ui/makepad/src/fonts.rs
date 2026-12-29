//! Register a system face once, keeping the theme's Latin, Chinese and emoji fallbacks.
use fontdb::{Database, Family, Query, Weight};
use makepad_widgets::{
    Align, Cx, DrawText, LiveValue,
    makepad_draw::text::{
        font::FontId,
        font_face::FontFace,
        font_family::FontFamilyId,
        fonts::Fonts,
        layouter::{BorrowedLayoutParams, LaidoutText, LayoutOptions, Settings, Span, Style},
        loader::{FontDefinition, FontFamilyDefinition},
    },
};
use std::{cell::RefCell, rc::Rc, sync::LazyLock};

// Makepad joins multipart fonts into a separate buffer and keeps the source chunks in Cx.
pub fn release_font_chunks(cx: &mut Cx) {
    if cx.in_makepad_studio() || !cx.has_global::<Rc<RefCell<Fonts>>>() {
        return;
    }
    let registry = cx.live_registry.clone();
    let registry = registry.borrow();
    let Some(nodes) = registry
        .main_module
        .as_ref()
        .and_then(|main| registry.module_id_to_expanded_nodes(main.module_id))
    else {
        return;
    };
    let mut chunks = std::collections::HashMap::new();
    let fonts = cx.get_global::<Rc<RefCell<Fonts>>>().borrow();
    for node in nodes {
        match &node.value {
            LiveValue::Font(font) => {
                let joined =
                    font.paths.len() > 1 && fonts.is_font_known(font.to_live_id().0.into());
                for path in font.paths.iter() {
                    *chunks.entry(path.as_str()).or_insert(true) &= joined;
                }
            }
            LiveValue::Dependency(path) => {
                chunks.insert(path.as_str(), false);
            }
            _ => {}
        }
    }
    drop(fonts);
    for (path, disposable) in chunks {
        if disposable {
            let _ = cx.take_dependency(path);
        }
    }
}

pub fn init_layout_cache(cx: &mut Cx) {
    const LAYOUT_CACHE_SIZE: usize = 512;

    if cx.has_global::<Rc<RefCell<Fonts>>>() {
        return;
    }
    let mut fonts = Fonts::new(
        cx,
        Settings {
            cache_size: LAYOUT_CACHE_SIZE,
            ..Default::default()
        },
    );
    fonts.define_font_family(0.into(), FontFamilyDefinition { font_ids: vec![] });
    cx.set_global(Rc::new(RefCell::new(fonts)));
}

static DATABASE: LazyLock<Database> = LazyLock::new(|| {
    let mut db = Database::new();
    db.load_system_fonts();
    db
});

fn face(name: &str, weight: Weight) -> Option<fontdb::ID> {
    DATABASE.query(&Query {
        families: &[Family::Name(name)],
        weight,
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
    .find(|name| face(name, Weight::NORMAL).is_some())
    .unwrap_or_default()
});

pub fn available(name: &str) -> bool {
    name.is_empty() || face(name, Weight::NORMAL).is_some()
}

fn register(cx: &mut Cx, draw: &DrawText, name: &str, weight: Weight) -> Option<FontFamilyId> {
    let id = face(name, weight)?;
    let key = format!("reader:{id:?}");
    let family = FontFamilyId::from(key.as_str());
    let fonts = cx.get_global::<Rc<RefCell<Fonts>>>().clone();
    if !fonts.borrow().is_font_family_known(family) {
        let (data, index) =
            DATABASE.with_face_data(id, |bytes, index| (Rc::new(bytes.to_vec()), index))?;
        // Makepad expects definition data to be parseable when the first glyph is loaded.
        FontFace::from_data_and_index(data.clone(), index)?;
        let font = FontId::from(key.as_str());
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

pub fn layout(
    cx: &mut Cx,
    draw: &DrawText,
    name: &str,
    tracked: &txtreader_core::tracking::TrackedText,
    headings: &[usize],
    width: f32,
) -> Rc<LaidoutText> {
    let text = tracked.text.as_str();
    let name = if name.is_empty() {
        *DEFAULT_FAMILY
    } else {
        name
    };
    if !text.is_empty()
        && !name.is_empty()
        && let Some(body) = register(cx, draw, name, Weight::LIGHT)
    {
        let heading = register(cx, draw, name, Weight::NORMAL).unwrap_or(body);
        let mut spans: Vec<Span> = Vec::new();
        let mut at = 0;
        for paragraph in text.split_inclusive('\n') {
            let start = tracked.source(at..at).start;
            let font_family_id = if headings.binary_search(&start).is_ok() {
                heading
            } else {
                body
            };
            if let Some(last) = spans
                .last_mut()
                .filter(|span| span.style.font_family_id == font_family_id)
            {
                last.len += paragraph.len();
            } else {
                spans.push(Span {
                    style: Style {
                        font_family_id,
                        font_size_in_pts: draw.text_style.font_size,
                        color: None,
                    },
                    len: paragraph.len(),
                });
            }
            at += paragraph.len();
        }
        return cx
            .get_global::<Rc<RefCell<Fonts>>>()
            .borrow_mut()
            .get_or_layout(BorrowedLayoutParams {
                text,
                spans: &spans,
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
