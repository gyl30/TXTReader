use super::{EventMsg, Tx, enabled};
use fltk::{
    app,
    button::Button,
    draw,
    enums::{Align, CallbackTrigger, Color, ColorDepth, Font, FrameType},
    frame::Frame,
    group::Flex,
    image::RgbImage,
    input::Input,
    menu::{MenuButton, MenuFlag},
    prelude::*,
};
use txtreader_core::{
    Action, Screen,
    toolbar::{self, Tool},
};

pub struct Toolbar {
    pub row: Flex,
    pub search: Input,
    field: Flex,
    clear: Button,
    buttons: Vec<(Tool, Button)>,
    separators: Vec<Frame>,
    compact: Option<bool>,
    recent: MenuButton,
}

fn font_menu(tx: Tx) -> MenuButton {
    let mut menu = MenuButton::default();
    menu.hide();
    menu.add_choice("默认字体");
    menu.set_text_size(13);
    for name in app::fonts() {
        menu.add_choice(&name.replace(['/', '|', '&'], " "));
    }
    menu.set_callback(move |list| {
        let name = usize::try_from(list.value() - 1)
            .ok()
            .and_then(app::font_name)
            .unwrap_or_default();
        tx.send(EventMsg::Send(Action::FontFamily(name)));
    });
    menu
}

fn search_field(tx: Tx) -> (Flex, Input, Button) {
    let mut field = Flex::default().row();
    field.set_margins(0, 5, 0, 5);
    field.set_pad(0);
    let mut input = Input::default();
    input.set_text_size(13);
    input.set_tooltip("搜索全文（/）");
    input.set_trigger(CallbackTrigger::Changed);
    input.draw(|input| {
        if input.value().is_empty() && !input.has_focus() {
            draw::set_draw_color(input.text_color());
            draw::set_font(Font::Helvetica, 13);
            draw::draw_text2(
                "搜索...",
                input.x() + 6,
                input.y(),
                input.w() - 12,
                input.h(),
                Align::Left | Align::Inside,
            );
        }
    });
    let mut clear = Button::default().with_label("×");
    clear.set_tooltip("清除");
    clear.set_frame(FrameType::FlatBox);
    clear.hide();
    field.fixed(&clear, 18);
    field.end();
    let mut button = clear.clone();
    let container = field.clone();
    input.set_callback(move |entry| {
        let empty = entry.value().is_empty();
        if empty {
            tx.send(EventMsg::Send(Action::Search(String::new())));
        }
        if button.visible() == empty {
            super::visible(&mut button, !empty);
            container.recalc();
        }
    });
    let mut entry = input.clone();
    clear.set_callback(move |_| {
        entry.set_value("");
        entry.do_callback();
        app::set_focus(&entry);
    });
    (field, input, clear)
}

impl Toolbar {
    pub fn new(tx: Tx) -> Self {
        let mut row = Flex::default().row();
        row.set_pad(0);
        row.set_margins(6, 5, 6, 5);
        row.set_frame(FrameType::FlatBox);
        let mut buttons = Vec::new();
        let mut separators = Vec::new();
        let mut search = None;
        let mut recent = MenuButton::default();
        recent.hide();
        recent.set_text_size(13);
        for tool in Tool::ALL {
            if tool.separator_before() {
                let mut line = Frame::default();
                line.draw(|f| {
                    draw::set_draw_color(f.color());
                    draw::draw_line(f.x() + 4, f.y() + 7, f.x() + 4, f.y() + f.h() - 7);
                });
                row.fixed(&line, 8);
                separators.push(line);
            }
            if tool == Tool::Previous {
                Frame::default();
                let (field, input, clear) = search_field(tx);
                row.fixed(&field, toolbar::SEARCH_MIN as i32);
                search = Some((field, input, clear));
            }
            let mut button = Button::default();
            button.set_label_size(13);
            button.set_align(Align::Inside | Align::ImageNextToText);
            button.set_frame(FrameType::FlatBox);
            match tool {
                Tool::Font => {
                    let mut menu = font_menu(tx);
                    button.set_callback(move |b| {
                        menu.resize(b.x(), b.y(), b.w(), b.h());
                        menu.popup();
                    });
                }
                Tool::Recent => button.emit(tx, EventMsg::Recent),
                Tool::Open => button.emit(tx, EventMsg::Choose),
                _ => button.emit(tx, EventMsg::Send(tool.action().unwrap())),
            }
            row.fixed(&button, toolbar::text_width(tool) as i32);
            buttons.push((tool, button));
        }
        row.end();
        let (field, search, clear) = search.unwrap();
        Self {
            row,
            field,
            search,
            clear,
            buttons,
            separators,
            compact: None,
            recent,
        }
    }

    pub fn recent(&mut self, screen: &Screen) -> Option<usize> {
        let (_, anchor) = self.buttons.iter().find(|(t, _)| *t == Tool::Recent)?;
        let menu = &mut self.recent;
        menu.clear();
        menu.resize(anchor.x(), anchor.y(), anchor.w(), anchor.h());
        for (i, file) in screen.recent_files.iter().enumerate() {
            // FLTK parses menu separators and mnemonics before displaying labels.
            let name = file
                .name
                .replace(['|', '/', '\\', '\t', '\n', '\r'], " ")
                .replace('&', "&&");
            menu.add_choice(&format!("{}  {name}", i + 1));
        }
        if screen.recent_files.is_empty() {
            menu.add_choice("（无最近文件）");
            menu.set_mode(0, MenuFlag::Inactive);
        } else {
            menu.set_mode(screen.recent_files.len() as i32 - 1, MenuFlag::MenuDivider);
        }
        let clear = menu.add_choice("清空列表");
        if screen.recent_files.is_empty() {
            menu.set_mode(clear, MenuFlag::Inactive);
        }
        menu.popup()?;
        usize::try_from(menu.value()).ok()
    }

    pub fn set_query(&mut self, query: &str) {
        self.search.set_value(query);
        super::visible(&mut self.clear, !query.is_empty());
        self.field.recalc();
    }

    pub fn update(&mut self, s: &Screen, old: Option<&Screen>) {
        let width = self.row.w().max(0) as u32;
        let compact = width < toolbar::TEXT_WIDTH;
        let field = toolbar::search_width(width) as i32;
        let reflow = self.compact.replace(compact) != Some(compact);
        if self.field.w() != field {
            self.row.fixed(&self.field, field);
            self.row.recalc();
        }
        let p = s.theme.reader_palette(s.paper, s.ink);
        if old.is_none_or(|o| o.theme != s.theme || o.paper != s.paper) {
            self.row.set_color(Color::from_hex(p.window));
            for (tool, button) in &mut self.buttons {
                if !tool.active(s.scrolling, s.dynamic) {
                    button.set_color(Color::from_hex(p.window));
                }
            }
            self.row.redraw();
        }
        if !reflow
            && old.is_some_and(|o| {
                o.theme == s.theme
                    && o.ink == s.ink
                    && o.dynamic == s.dynamic
                    && o.scrolling == s.scrolling
                    && o.loaded == s.loaded
                    && o.has_matches == s.has_matches
            })
        {
            return;
        }
        self.clear.set_color(Color::from_hex(p.base));
        self.clear.set_label_color(Color::from_hex(p.muted));
        for line in &mut self.separators {
            line.set_color(Color::from_hex(p.border));
        }
        for (tool, button) in &mut self.buttons {
            let active = tool.active(s.scrolling, s.dynamic);
            let available = s.tool_enabled(*tool);
            enabled(button, available);
            button.set_tooltip(tool.hint(s.scrolling, s.dynamic));
            button.set_color(Color::from_hex(if active { p.selected } else { p.window }));
            button.set_selection_color(Color::from_hex(p.hover));
            button.set_label_color(Color::from_hex(p.text));
            if compact {
                button.set_label("");
                let data = tool.rgba(s.scrolling, if available { p.text } else { p.muted }, 18);
                button.set_image(RgbImage::new(&data, 18, 18, ColorDepth::Rgba8).ok());
                self.row.fixed(button, toolbar::ICON_WIDTH as i32);
            } else {
                button.set_image(None::<RgbImage>);
                button.set_label(tool.label(s.scrolling));
                self.row.fixed(button, toolbar::text_width(*tool) as i32);
            }
        }
        self.row.recalc();
        self.row.redraw();
    }
}
