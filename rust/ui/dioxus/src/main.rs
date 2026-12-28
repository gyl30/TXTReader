#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(all(feature = "tray", target_os = "linux"))]
mod tray;

mod frame;

use dioxus::{
    desktop::{self, LogicalSize, WindowBuilder},
    prelude::*,
};
use std::{ops::Range, sync::Arc, time::Duration};
use txtreader_core::{
    Action, Desktop, Tab,
    toolbar::{Tool, text_width},
};

fn main() {
    let window = WindowBuilder::new()
        .with_title(txtreader_core::APPLICATION_TITLE)
        .with_decorations(false)
        .with_inner_size(LogicalSize::new(1024., 768.))
        .with_min_inner_size(LogicalSize::new(720., 430.));
    LaunchBuilder::desktop()
        .with_cfg(
            desktop::Config::new()
                .with_window(window)
                .with_menu(None)
                .with_disable_drag_drop_handler(cfg!(target_os = "linux")),
        )
        .launch(reader);
}

fn open(mut doc: Signal<Desktop>) {
    if let Some(file) = rfd::FileDialog::new()
        .add_filter("文本文件", &["txt"])
        .pick_file()
    {
        doc.write().dispatch(Action::Open(file));
    }
}

// Keep the text and list subtrees mounted when only the animated paper changes.
#[component]
fn Page(
    body: Arc<str>,
    highlights: Arc<[Range<usize>]>,
    active: Option<usize>,
    headings: Arc<[usize]>,
    indent: bool,
) -> Element {
    let mut offset = 0;
    let mut paragraphs = Vec::new();
    let mut hits = highlights.iter().peekable();
    for paragraph in body.split_inclusive('\n') {
        let class = if headings.binary_search(&offset).is_ok() {
            if offset > 0 || indent {
                "heading indent"
            } else {
                "heading"
            }
        } else if (offset > 0 || indent) && !paragraph.starts_with(char::is_whitespace) {
            "indent"
        } else {
            ""
        };
        let end = offset + paragraph.len();
        let mut parts = Vec::new();
        while let Some(hit) = hits.peek().filter(|r| r.start < end) {
            let start = offset.max(hit.start);
            let plain = &body[offset..start];
            offset = hit.end.min(end);
            let marked = &body[start..offset];
            let style = if active == Some(hit.start) {
                "current"
            } else {
                ""
            };
            parts.push(rsx! {{plain} mark { class:style, {marked}}});
            if offset < hit.end {
                break;
            }
            hits.next();
        }
        let tail = &body[offset..end];
        paragraphs.push(rsx! {span {class, for part in parts {{part}} {tail}}});
        offset = end;
    }
    rsx! { for paragraph in paragraphs {{paragraph}} }
}

#[component]
fn SidebarEntries(
    mut doc: Signal<Desktop>,
    items: Arc<Vec<String>>,
    hints: Arc<Vec<String>>,
    marks: bool,
    revision: u64,
    selected: Option<usize>,
) -> Element {
    use_effect(use_reactive((&selected, &items), move |_| {
        let _ = document::eval(
            "requestAnimationFrame(()=>document.querySelector('#list .active')?.scrollIntoView({block:'nearest'}))",
        );
    }));
    rsx! {
        div { id:"list",role:"group",aria_label:"侧栏条目","data-marks":"{marks}", "data-revision":"{revision}",
            for (i,item) in items.iter().enumerate() {
                button {title:"{hints[i]}",tabindex:if i==selected.unwrap_or(0) {0}else{-1}, class:if Some(i)==selected {"active"}else{""},
                    aria_current:if Some(i)==selected {"true"}else{"false"},
                    onkeydown:move |e| {
                        if e.key()==Key::Delete && !e.is_auto_repeating() && e.modifiers().is_empty() && !e.is_composing()
                            && selected==Some(i) && doc.peek().sidebar_visible() && doc.peek().tab()==Tab::Marks {
                            e.prevent_default(); e.stop_propagation();
                            doc.write().dispatch(Action::DeleteMark);
                            if doc.peek().screen().selected.is_none() {
                                focus_paper();
                            }
                        }
                    },
                    onclick:move |_|doc.write().dispatch(Action::Item(i)),"{item}" }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Reading,
    Find,
}

fn focus_paper() {
    let _ = document::eval(
        "(document.getElementById('paper').hidden ? document.getElementById('reader') : document.getElementById('paper')).focus()",
    );
}

#[cfg(target_os = "linux")]
fn use_file_drop(doc: Signal<Desktop>) {
    use desktop::wry::WebViewExtUnix;
    use gtk::{DestDefaults, gdk::DragAction, prelude::*};

    let window = desktop::use_window();
    use_hook(move || {
        // WebKitGTK 不保证派发 DOM drop，直接由 GTK 在释放时请求 URI。
        let view = window.webview.webview();
        view.drag_dest_set(DestDefaults::ALL, &[], DragAction::COPY);
        view.drag_dest_add_uri_targets();
        view.connect_drag_motion(|_, _, _, _, _| true);
        view.connect_drag_drop(|_, _, _, _, _| true);
        view.connect_drag_data_received(move |_, _, _, _, data, _, _| {
            let mut doc = doc;
            if let Some(uri) = data.uris().first()
                && let Some(path) = txtreader_core::commands::dropped_uri(uri)
                && let Ok(mut desktop) = doc.try_write()
            {
                desktop.dispatch(Action::DropFile(path));
            }
        });
    });
}

fn recent(mut doc: Signal<Desktop>) {
    let files = doc.peek().screen().recent_files;
    let mut menu = document::eval(concat!(
        include_str!("../../tauri/web/recent.js"),
        "\ndioxus.send(await chooseRecent(await dioxus.recv()));"
    ));
    if menu.send(&*files).is_err() {
        return;
    }
    spawn(async move {
        if let Ok(Some(index)) = menu.recv::<Option<usize>>().await {
            let mut reader = doc.write();
            if index < files.len() {
                reader.dispatch(Action::OpenRecent(index));
            } else if index == files.len() && reader.recent().len() == index && index != 0 {
                reader.clear_recent_confirmed();
            }
        }
    });
}

fn reader() -> Element {
    let mut doc = use_signal(Desktop::new);
    use_hook(move || {
        let wake = dioxus_core::schedule_update();
        doc.peek().on_theme_change(move || wake());
    });
    #[cfg(target_os = "linux")]
    use_file_drop(doc);
    use_effect(move || {
        let mut sidebar = document::eval(concat!(
            include_str!("../../tauri/web/sidebar.js"),
            "\nwatchSidebarWidth(width => dioxus.send(width)); await dioxus.recv();"
        ));
        spawn(async move {
            while let Ok(width) = sidebar.recv::<f32>().await {
                doc.write().dispatch(Action::SidebarWidth(width));
            }
        });
    });
    use_effect(move || {
        let mut menu = document::eval(concat!(
            include_str!("../../tauri/web/reading-menu.js"),
            "\ninstallReadingMenu(command => dioxus.send(command)); await dioxus.recv();"
        ));
        spawn(async move {
            while let Ok((kind, start, end, revision)) =
                menu.recv::<(String, usize, usize, u64)>().await
            {
                if kind == "delete" {
                    doc.write().delete_bookmark(start, revision);
                    continue;
                }
                if kind == "visible" {
                    doc.peek().report_visible(revision, start);
                    if doc.peek().needs_reflow() {
                        doc.write().dispatch(Action::Tick);
                    }
                    continue;
                }
                doc.write().dispatch(if kind == "marks" {
                    Action::Tab(Tab::Marks)
                } else {
                    Action::ToggleMarkAt {
                        line: start..end,
                        revision,
                    }
                });
            }
        });
    });
    let s = doc.read().screen();
    let mut query = use_signal(String::new);
    let mut panel = use_signal(|| Panel::Reading);
    let mut editing = use_signal(|| None::<String>);
    use_effect(use_reactive((&s.book_revision,), move |_| {
        let _ = document::eval("document.getElementById('recent-menu')?.close()");
        editing.set(None);
        panel.set(Panel::Reading);
        query.set(String::new());
        let _ = document::eval("window.getSelection().removeAllRanges()");
        focus_paper();
    }));
    let mut leave_search = move || {
        panel.set(Panel::Reading);
        focus_paper();
    };
    let mut show_find = move || {
        panel.set(Panel::Find);
        let _ = document::eval(
            "requestAnimationFrame(()=>{const q=document.getElementById('query');q?.focus();q?.select()})",
        );
    };
    use_effect(use_reactive((&s.query,), move |(q,)| query.set(q)));
    let fullscreen = s.fullscreen;
    use_effect(use_reactive((&fullscreen,), move |_| {
        panel.set(Panel::Reading);
        focus_paper();
    }));
    let theme = s.theme;
    #[cfg(all(feature = "tray", target_os = "linux"))]
    tray::use_tray(doc, theme);
    let mut choosing_font = use_signal(|| false);
    let title = s.title.clone();
    use_effect(use_reactive((&fullscreen, &title), move |(full, title)| {
        desktop::window().set_fullscreen(full);
        desktop::window().set_title(&title);
    }));
    use_effect(use_reactive((&theme,), move |(theme,)| {
        if let Ok(icon) = desktop::tao::window::Icon::from_rgba(theme.app_icon().to_vec(), 32, 32) {
            desktop::window().set_window_icon(Some(icon));
        }
    }));
    let interval = if s.scrolling {
        Some(25)
    } else if s.busy || s.dynamic {
        Some(100)
    } else {
        None
    };
    use_resource(use_reactive((&interval,), move |(interval,)| async move {
        let Some(ms) = interval else {
            return;
        };
        loop {
            futures_timer::Delay::new(Duration::from_millis(ms)).await;
            doc.write().dispatch(Action::Tick);
        }
    }));
    let loaded = s.loaded;
    let mut send = move |action| doc.write().dispatch(action);
    let mut find = move || {
        let text = query();
        if !txtreader_core::commands::keep_search_open(fullscreen, &text) {
            panel.set(Panel::Reading);
        }
        send(Action::Search(text));
        focus_paper();
    };
    let start_rule = move || doc.peek().screen().rule;
    let mut focus_marks = use_signal(|| false);
    use_effect(move || {
        if focus_marks() {
            focus_marks.set(false);
            let _ = document::eval("document.querySelector('#list button.active')?.focus()");
        }
    });
    let clear_pending = s.clear_pending;
    let keydown = move |e: KeyboardEvent| {
        if e.is_composing() {
            return;
        }
        let ctrl = e
            .modifiers()
            .intersects(Modifiers::CONTROL | Modifiers::META);
        let key = e.key().to_string().to_lowercase();
        if e.is_auto_repeating() && txtreader_core::commands::toggle_shortcut(&key, ctrl) {
            e.prevent_default();
            return;
        }
        if ctrl && key == "o" {
            open(doc);
        } else if ctrl && key == "r" {
            editing.set(Some(start_rule()));
        } else if !ctrl && key == "'" {
            doc.write().key("'", false, false);
            if doc.peek().tab() == Tab::Marks && doc.peek().screen().selected.is_some() {
                focus_marks.set(true);
            } else {
                focus_paper();
            }
        } else if key == "/" {
            show_find();
        } else if key == "escape" && !clear_pending && panel() != Panel::Reading {
            panel.set(Panel::Reading);
            focus_paper();
        } else if key == " "
            || !doc.write().key(
                key.trim_start_matches("arrow"),
                ctrl,
                e.modifiers().contains(Modifiers::SHIFT),
            )
        {
            return;
        }
        e.prevent_default();
    };
    let style = format!(
        "color:#{:06x};background:#{:06x};font-size:{}px;line-height:{};letter-spacing:{}px;\
        --heading_ink:#{:06x};--heading-space:{}px;--paragraph-gap:{}px;\
        --match_bg:#{:06x};--match_fg:#{:06x};--match_tint:#{:06x};--scroll-y:{}px",
        s.ink,
        s.paper,
        s.font_size,
        s.line_height() / s.font_size,
        s.letter_spacing,
        s.heading_ink,
        s.heading_space(),
        s.paragraph_gap(),
        s.match_bg,
        s.match_fg,
        s.match_tint,
        s.scroll_y
    );
    let scrolling = s.scrolling;
    let frame_style = frame::style(&s);
    let clear_label = s.clear_label();
    rsx! {
        style { {include_str!("../../tauri/web/reader.css")} }
        div {
            id:"reader", tabindex:-1, "data-theme":theme.id(), style:frame_style, class:if fullscreen {"full"}else{""},
            onkeydown:keydown,
            ondragover:move |e|e.prevent_default(),
            ondrop:move |e| {
                e.prevent_default();
                #[cfg(not(target_os = "linux"))]
                if let Some(file)=e.data_transfer().files().first(){send(Action::DropFile(file.path()));}
            },
            if !fullscreen {
                frame::TitleBar {title:s.title.clone(),theme}
            }
            div {class:"toolbar",
                if !fullscreen || panel()==Panel::Find {
                    header {
                        for tool in Tool::ALL.into_iter().take(16) {
                            button {
                                class:if tool.separator_before() {"separator"}else{""},
                                class:if tool.active(scrolling,s.dynamic) {"active"}else{""},
                                width:"{text_width(tool)}px", disabled:!s.tool_enabled(tool),
                                id:(tool==Tool::Recent).then_some("recent"),
                                aria_haspopup:(tool==Tool::Recent).then_some("dialog"),
                                title:tool.hint(scrolling,s.dynamic), aria_label:tool.hint(scrolling,s.dynamic),
                                aria_pressed:tool.active(scrolling,s.dynamic),
                                onclick:move |_|match tool {
                                    Tool::Recent=>recent(doc), Tool::Open=>open(doc), Tool::Font=>choosing_font.set(true),
                                    _=>send(tool.action().unwrap()),
                                },
                                i {dangerous_inner_html:tool.svg(scrolling)}
                                span { {tool.label(scrolling)} }
                            }
                        }
                    }
                }
                if !fullscreen || panel()==Panel::Find {
                    form {id:"searchbar",role:"search",onsubmit:move |e|{e.prevent_default();find();},
                        input {
                            onmounted:move |_| {
                                if fullscreen {
                                    let _ = document::eval("document.getElementById('query').focus()");
                                }
                            },
                            id:"query", disabled:!loaded, r#type:"search",aria_label:"全文查找",placeholder:"搜索全文  /",value:"{query}",
                            oninput:move |e| {query.set(e.value());if query.read().is_empty(){send(Action::Search(String::new()));}},
                            onkeydown:move |e| {
                                if e.is_composing() { e.stop_propagation(); return; }
                                let ctrl = e.modifiers().intersects(Modifiers::CONTROL | Modifiers::META);
                                if !txtreader_core::commands::window_shortcut(&e.key().to_string().to_lowercase(),ctrl) {
                                    e.stop_propagation();
                                }
                                if e.key()==Key::Escape {e.prevent_default();leave_search();}
                            }
                        }
                        for tool in [Tool::Previous,Tool::Next] {
                            button { r#type:"button",width:"50px", title:tool.hint(false,s.dynamic), aria_label:tool.hint(false,s.dynamic),
                                disabled:!s.tool_enabled(tool),onclick:move |_|send(tool.action().unwrap()),
                                i {dangerous_inner_html:tool.svg(false)}
                                span { {tool.label(false)} }
                            }
                        }
                    }
                }
            }
            if choosing_font() {
                nav {
                    label {"设置字体 " input {placeholder:"系统默认",maxlength:128,value:"{s.font_family}",
                        onkeydown:move |e|{e.stop_propagation(); if e.key()==Key::Escape {choosing_font.set(false);}},
                        onchange:move |e|send(Action::FontFamily(e.value().trim().to_owned()))
                    }}
                    button {onclick:move |_|choosing_font.set(false),"完成"}
                }
            }
            if let Some(rule)=editing() {
                nav {
                    label { r#for:"regex", "章节正则" }
                    input {
                        id:"regex",onmounted:move |_|{let _=document::eval("document.getElementById('regex').select()");},value:"{rule}",placeholder:"留空不修改",oninput:move |e|editing.set(Some(e.value())),
                        onkeydown:move |e| {
                            e.stop_propagation();
                            if e.is_composing() { return; }
                            if e.key()==Key::Enter {send(Action::Rule(editing().unwrap_or_default()));}
                            if matches!(e.key(),Key::Enter|Key::Escape){editing.set(None);focus_paper();}
                        }
                    }
                    button {onclick:move |_|{send(Action::Rule(rule.clone()));editing.set(None);focus_paper();},"应用"}
                    button {onclick:move |_|{editing.set(None);focus_paper();},"取消"}
                }
            }
            main { style:"--sidebar-width:{s.sidebar_width}px",
                if s.sidebar {
                    aside {
                        section {hidden:!s.show_tabs(),
                            for (label,tab) in [("目录",Tab::Chapters),("书签",Tab::Marks),("搜索",Tab::Matches)] {
                                button {aria_pressed:s.tab==tab,class:if s.tab==tab {"active"}else{""},onclick:move |_|send(Action::Tab(tab)),"{label}"}
                            }
                        }
                        if !s.empty_hint.is_empty() { p {role:"status",white_space:"pre-line", "{s.empty_hint}"} }
                        SidebarEntries { doc, items:s.items.clone(), hints:s.item_hints.clone(), marks:s.tab==Tab::Marks, revision:s.items_revision, selected:s.selected }
                        if s.paged() || s.enabled(&Action::ClearRecent) || s.tab==Tab::Marks {
                            section {
                                if s.paged() {
                                    button {disabled:!s.can_prev_group,onclick:move |_|send(Action::ListPage(-1)),"上一组"}
                                    button {disabled:!s.can_next_group,onclick:move |_|send(Action::ListPage(1)),"下一组"}
                                }
                                if s.enabled(&Action::ClearRecent) { button {onclick:move |_|send(Action::ClearRecent),"{clear_label}"} }
                                if s.tab==Tab::Marks { button {disabled:!s.enabled(&Action::DeleteMark),onclick:move |_|send(Action::DeleteMark),"删除书签"} }
                            }
                        }
                    }
                    div { id:"splitter", role:"separator", tabindex:0, aria_label:"侧栏宽度",
                        aria_orientation:"vertical",aria_valuemin:"160",aria_valuenow:"{s.sidebar_width}" }
                }
                article {
                    id:"paper",tabindex:0,style:"{style}",aria_label:"正文",class:if s.scroll_y > 0. {"scrolling"}else{""},
                    onmounted:move |_|focus_paper(),
                    onkeydown:move |e|if e.key().to_string()==" "{e.prevent_default();send(Action::Page(1));},
                    onresize:move |e| {
                        if let Ok(sz)=e.get_content_box_size() && sz.width>0. && sz.height>0. {send(Action::Resize{width:sz.width as f32,height:sz.height as f32});}
                    },
                    onwheel:move |e|{
                        let dy=e.delta().strip_units().y;
                        if dy!=0. {send(Action::Lines(if dy>0.{3}else{-3}));}
                    },
                    div {id:"body", max_width:"{s.width}px",
                        "data-revision":if loaded {s.body_revision.to_string()}else{String::new()},
                        "data-bookmarks":format!("{:?}",s.bookmarks),
                        font_family:if s.font_family.is_empty() {"inherit".to_string()}else{format!("{:?}", s.font_family)},
                        Page {body:s.body,highlights:s.highlights,active:s.active_hit,headings:s.headings,indent:s.indent}}
                }
            }
            if !fullscreen && (loaded || !s.status.is_empty()) {
                footer {
                    span { title:"{s.status}", "{s.chapter_label}"}
                    output {"{s.search_label}"}
                    output {"{s.progress_label}"}
                }
            }
        }
    }
}
