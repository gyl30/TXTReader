use super::{Message, Sender};
use gtk4::{self as gtk, gdk, glib, prelude::*};
use std::cell::Cell;
use txtreader_core::{
    Screen,
    toolbar::{self, Tool},
};

pub struct Toolbar {
    pub view: gtk::ScrolledWindow,
    buttons: Vec<(Tool, gtk::Button)>,
    compact: Cell<Option<bool>>,
}

impl Toolbar {
    pub fn new(tx: &Sender<Message>, search: &gtk::Entry) -> Self {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.add_css_class("tools");
        let mut buttons = Vec::new();
        for tool in Tool::ALL {
            if tool.separator_before() {
                row.append(&gtk::Separator::new(gtk::Orientation::Vertical));
            }
            if tool == Tool::Previous {
                let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                spacer.set_hexpand(true);
                row.append(&spacer);
                row.append(search);
            }
            let button = gtk::Button::new();
            let tx = tx.clone();
            button.connect_clicked(move |_| {
                let _ = tx.send(match tool {
                    Tool::Open => Message::Open,
                    Tool::Font => Message::ChooseFont,
                    _ => Message::Act(tool.action().unwrap()),
                });
            });
            row.append(&button);
            buttons.push((tool, button));
        }
        // 隔离整排文字的最小宽度，让窗口能先收缩，再切换到图标。
        let view = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .height_request(toolbar::HEIGHT as i32)
            .child(&row)
            .build();
        Self {
            view,
            buttons,
            compact: Cell::new(None),
        }
    }

    pub fn update(&self, screen: &Screen, old: Option<&Screen>, search: &gtk::Entry) {
        let width = self.view.width() as u32;
        let compact = width > 0 && width < toolbar::TEXT_WIDTH;
        let field = toolbar::search_width(width);
        if search.width_request() != field as i32 {
            search.set_width_request(field as i32);
        }
        if self.compact.replace(Some(compact)) == Some(compact)
            && old.is_some_and(|s| {
                s.theme == screen.theme
                    && s.ink == screen.ink
                    && s.scrolling == screen.scrolling
                    && s.dynamic == screen.dynamic
                    && s.loaded == screen.loaded
                    && s.has_matches == screen.has_matches
            })
        {
            return;
        }
        let p = screen.theme.reader_palette(screen.paper, screen.ink);
        for (tool, button) in &self.buttons {
            let enabled = screen.tool_enabled(*tool);
            button.set_sensitive(enabled);
            button.set_tooltip_text(Some(tool.hint(screen.scrolling)));
            if tool.active(screen.scrolling, screen.dynamic) {
                button.add_css_class("active");
            } else {
                button.remove_css_class("active");
            }
            if compact {
                let bytes = tool.rgba(screen.scrolling, if enabled { p.text } else { p.muted }, 18);
                let texture = gdk::MemoryTexture::new(
                    18,
                    18,
                    gdk::MemoryFormat::R8g8b8a8,
                    &glib::Bytes::from_owned(bytes),
                    72,
                );
                let image = gtk::Image::from_paintable(Some(&texture));
                image.set_pixel_size(18);
                image.set_halign(gtk::Align::Center);
                image.set_valign(gtk::Align::Center);
                button.set_child(Some(&image));
                button.set_width_request(toolbar::ICON_WIDTH as i32);
            } else {
                button.set_child(Some(&gtk::Label::new(Some(tool.label(screen.scrolling)))));
                button.set_width_request(toolbar::text_width(*tool) as i32);
            }
        }
    }
}
