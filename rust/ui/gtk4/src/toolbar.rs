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
                    Tool::Recent => Message::Recent,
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

    pub fn recent(&self, s: &Screen, window: &gtk::Window, tx: &Sender<Message>) {
        let Some((_, anchor)) = self.buttons.iter().find(|(t, _)| *t == Tool::Recent) else {
            return;
        };
        let menu = gtk::Popover::new();
        menu.set_parent(anchor);
        menu.set_has_arrow(false);
        menu.set_position(gtk::PositionType::Bottom);
        let rows = gtk::Box::new(gtk::Orientation::Vertical, 1);
        if s.recent_files.is_empty() {
            let empty = gtk::Label::new(Some("（无最近文件）"));
            empty.set_sensitive(false);
            rows.append(&empty);
        }
        for (i, file) in s.recent_files.iter().enumerate() {
            let popup = menu.downgrade();
            let sender = tx.clone();
            let item = super::button(&rows, "", move || {
                if let Some(menu) = popup.upgrade() {
                    menu.popdown();
                }
                let _ = sender.send(Message::Act(txtreader_core::Action::OpenRecent(i)));
            });
            let label = gtk::Label::new(Some(&file.name));
            label.set_xalign(0.);
            label.set_max_width_chars(42);
            label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            item.set_child(Some(&label));
            item.set_tooltip_text(Some(&file.path));
        }
        rows.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let popup = menu.downgrade();
        let parent = window.downgrade();
        let sender = tx.clone();
        let count = s.clear_count;
        let clear = super::button(&rows, "清空列表", move || {
            if let Some(menu) = popup.upgrade() {
                menu.popdown();
            }
            let Some(parent) = parent.upgrade() else {
                return;
            };
            let dialog = gtk::MessageDialog::builder()
                .transient_for(&parent)
                .modal(true)
                .text(txtreader_core::commands::clear_confirmation(count))
                .build();
            dialog.add_buttons(&[
                ("取消", gtk::ResponseType::Cancel),
                ("清空", gtk::ResponseType::Accept),
            ]);
            dialog.set_default_response(gtk::ResponseType::Cancel);
            let sender = sender.clone();
            dialog.connect_response(move |dialog, response| {
                if response == gtk::ResponseType::Accept {
                    let _ = sender.send(Message::ConfirmedClear);
                }
                dialog.close();
            });
            dialog.present();
        });
        clear.set_sensitive(!s.recent_files.is_empty());
        menu.set_child(Some(&rows));
        menu.connect_closed(|popup| popup.unparent());
        menu.popup();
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
            button.set_tooltip_text(Some(tool.hint(screen.scrolling, screen.dynamic)));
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
