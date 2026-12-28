use super::{Message, Sender, action, button};
use libui::{
    controls::{
        Button, FontButton, HorizontalBox as Row, Label,
        LayoutStrategy::{Compact, Stretchy},
        SearchEntry,
    },
    prelude::*,
};
use txtreader_core::{Action, Screen, toolbar::Tool};

#[cfg(target_os = "linux")]
use super::gtk_style;

#[cfg(target_os = "linux")]
type RecentList = std::rc::Rc<std::cell::RefCell<std::sync::Arc<Vec<txtreader_core::RecentFile>>>>;

pub struct Toolbar {
    pub row: Row,
    pub query: SearchEntry,
    buttons: Vec<(Tool, Button)>,
    #[cfg(target_os = "linux")]
    family: FontButton,
    #[cfg(target_os = "linux")]
    compact: Option<bool>,
    #[cfg(target_os = "linux")]
    recent: RecentList,
}

impl Toolbar {
    pub fn new(ui: &UI, tx: &Sender<Message>, shortcuts: &mut Row) -> Self {
        let mut row = Row::new();
        let mut family = FontButton::new();
        let set_font = tx.clone();
        family.on_changed(ui, move |b| {
            let _ = set_font.send(Message::Act(Action::FontFamily(b.font().family)));
        });
        #[cfg(target_os = "linux")]
        shortcuts.append(family.clone(), Compact);
        let query = SearchEntry::new();
        let mut buttons = Vec::new();
        #[cfg(target_os = "linux")]
        let recent = RecentList::default();
        for tool in Tool::ALL {
            if tool.separator_before() {
                row.append(Label::new("│"), Compact);
            }
            if tool == Tool::Previous {
                #[cfg(target_os = "linux")]
                {
                    row.append(Label::new(""), Stretchy);
                    row.append(query.clone(), Compact);
                }
                #[cfg(not(target_os = "linux"))]
                row.append(query.clone(), Stretchy);
            }
            let title = tool.label(false);
            let item = match tool {
                #[cfg(target_os = "linux")]
                Tool::Recent => {
                    let mut button = Button::new(title);
                    let tx = tx.clone();
                    let files = recent.clone();
                    button.on_clicked(move |anchor| {
                        super::gtk_recent::show(anchor, &files.borrow(), &tx)
                    });
                    row.append(button.clone(), Compact);
                    button
                }
                #[cfg(not(target_os = "linux"))]
                Tool::Recent => action(
                    &mut row,
                    tx,
                    title,
                    Action::Tab(txtreader_core::Tab::Recent),
                ),
                Tool::Open => button(&mut row, title, tx, || Message::Open),
                Tool::Font => {
                    #[cfg(target_os = "linux")]
                    {
                        button(&mut row, title, tx, || Message::ChooseFont)
                    }
                    #[cfg(not(target_os = "linux"))]
                    {
                        row.append(family.clone(), Compact);
                        continue;
                    }
                }
                _ => action(&mut row, tx, title, tool.action().unwrap()),
            };
            buttons.push((tool, item));
        }
        Self {
            row,
            query,
            buttons,
            #[cfg(target_os = "linux")]
            family,
            #[cfg(target_os = "linux")]
            compact: None,
            #[cfg(target_os = "linux")]
            recent,
        }
    }

    #[cfg(target_os = "linux")]
    pub fn choose_font(&self) {
        gtk_style::open_font(&self.family);
    }

    #[cfg(target_os = "linux")]
    pub fn bind(
        &self,
        window: &Window,
        rule: &Button,
        fullscreen: &Button,
        toggle: &Button,
        search: &Button,
    ) {
        let item = |tool| &self.buttons.iter().find(|(t, _)| *t == tool).unwrap().1;
        gtk_style::setup_toolbar(window, &self.row, &self.query);
        gtk_style::window_keys(
            window,
            item(Tool::Open),
            rule,
            fullscreen,
            item(Tool::Theme),
        );
        gtk_style::search_actions(&self.query, search, toggle, fullscreen, item(Tool::Scroll));
    }

    pub fn update(&mut self, s: &Screen, old: Option<&Screen>, width: i32) {
        #[cfg(target_os = "linux")]
        let resized = {
            use txtreader_core::toolbar;
            self.recent.replace(s.recent_files.clone());
            if old.is_none_or(|o| o.font_size != s.font_size || o.font_family != s.font_family) {
                gtk_style::selected_font(&self.family, &s.font_family, s.font_size);
            }
            let compact = width < toolbar::TEXT_WIDTH as i32;
            let field = toolbar::search_width(width.max(0) as u32);
            gtk_style::search_width(&self.query, field as i32);
            self.compact.replace(compact) != Some(compact)
        };
        #[cfg(not(target_os = "linux"))]
        let resized = false;
        if !resized
            && old.is_some_and(|o| {
                o.theme == s.theme
                    && o.ink == s.ink
                    && o.loaded == s.loaded
                    && o.dynamic == s.dynamic
                    && o.scrolling == s.scrolling
                    && o.has_matches == s.has_matches
            })
        {
            return;
        }
        for (tool, button) in &mut self.buttons {
            if s.tool_enabled(*tool) {
                button.enable();
            } else {
                button.disable();
            }
            #[cfg(target_os = "linux")]
            gtk_style::tool_button(button, *tool, s, self.compact == Some(true));
            #[cfg(not(target_os = "linux"))]
            button.set_text(tool.label(s.scrolling));
        }
    }
}
