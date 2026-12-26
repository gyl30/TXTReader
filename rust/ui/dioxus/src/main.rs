#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod frame;

use dioxus::{
    desktop::{self, LogicalSize, WindowBuilder},
    prelude::*,
};
use std::{ops::Range, sync::Arc, time::Duration};
use txtreader_core::{
    Action, Desktop, Tab,
    commands::{APPEARANCE, MATCHES, SPEED},
};

fn main() {
    let window = WindowBuilder::new()
        .with_title("TXTReader")
        .with_decorations(false)
        .with_inner_size(LogicalSize::new(1080., 760.))
        .with_min_inner_size(LogicalSize::new(640., 410.));
    LaunchBuilder::desktop()
        .with_cfg(desktop::Config::new().with_window(window).with_menu(None))
        .launch(reader);
}

fn open(mut doc: Signal<Desktop>) {
    if let Some(file) = rfd::FileDialog::new().pick_file() {
        doc.write().dispatch(Action::Open(file));
    }
}

// Keep the text and list subtrees mounted when only the animated paper changes.
#[component]
fn Page(body: String, highlights: Vec<Range<usize>>, active: Option<usize>) -> Element {
    let mut last = 0;
    let mut parts = Vec::new();
    for span in &highlights {
        let plain = &body[last..span.start];
        let marked = &body[span.clone()];
        let class = if active == Some(span.start) {
            "current"
        } else {
            ""
        };
        parts.push(rsx! {{plain} mark { class, {marked}}});
        last = span.end;
    }
    let end = &body[last..];
    rsx! { for part in parts {{part}} {end} }
}

#[component]
fn SidebarEntries(
    mut doc: Signal<Desktop>,
    items: Arc<Vec<String>>,
    selected: Option<usize>,
) -> Element {
    use_effect(use_reactive((&selected, &items), move |_| {
        let _ = document::eval(
            "requestAnimationFrame(()=>document.querySelector('#list .active')?.scrollIntoView({block:'nearest'}))",
        );
    }));
    rsx! {
        div { id:"list",role:"group",aria_label:"侧栏条目",
            for (i,item) in items.iter().enumerate() {
                button {title:"{item}",tabindex:if i==selected.unwrap_or(0) {0}else{-1}, class:if Some(i)==selected {"active"}else{""},
                    aria_current:if Some(i)==selected {"true"}else{"false"},
                    onclick:move |_|doc.write().dispatch(Action::Item(i)),"{item}" }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Reading,
    Find,
    Settings,
}

fn focus_paper() {
    let _ = document::eval("document.getElementById('paper').focus()");
}

fn reader() -> Element {
    let mut doc = use_signal(Desktop::new);
    use_effect(|| {
        let _ = document::eval(include_str!("../../tauri/web/sidebar.js"));
    });
    let s = doc.read().screen();
    let mut query = use_signal(String::new);
    let mut panel = use_signal(|| Panel::Reading);
    let mut editing = use_signal(|| None::<String>);
    let mut toggle = move |next| {
        if panel() == next {
            panel.set(Panel::Reading);
            focus_paper();
        } else {
            panel.set(next);
        }
    };
    let mut show_find = move || {
        panel.set(Panel::Find);
        let _ = document::eval(
            "requestAnimationFrame(()=>{const q=document.getElementById('query');q?.focus();q?.select()})",
        );
    };
    use_effect(use_reactive((&s.query,), move |(q,)| query.set(q)));
    let fullscreen = s.fullscreen;
    let theme = s.theme;
    let theme_name = theme.name();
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
    let active = s.dynamic || s.scrolling;
    use_resource(use_reactive((&active,), move |(active,)| async move {
        if !active {
            return;
        }
        loop {
            futures_timer::Delay::new(Duration::from_millis(100)).await;
            doc.write().dispatch(Action::Tick);
        }
    }));
    let loaded = s.loaded;
    let mut send = move |action| doc.write().dispatch(action);
    let mut find = move || {
        send(Action::Search(query()));
        focus_paper();
    };
    let start_rule = move || doc.peek().screen().rule;
    let clear_pending = s.clear_pending;
    let keydown = move |e: KeyboardEvent| {
        if e.is_composing() {
            return;
        }
        let ctrl = e
            .modifiers()
            .intersects(Modifiers::CONTROL | Modifiers::META);
        let key = e.key().to_string().to_lowercase();
        if ctrl && key == "o" {
            open(doc);
        } else if ctrl && key == "r" {
            if loaded {
                editing.set(Some(start_rule()));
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
        --match_bg:#{:06x};--match_fg:#{:06x};--match_tint:#{:06x}",
        s.ink,
        s.paper,
        s.font_size,
        s.line_spacing,
        s.letter_spacing,
        s.match_bg,
        s.match_fg,
        s.match_tint
    );
    let mark_label = s.mark_label();
    let clear_label = s.clear_label();
    let progress = (s.progress * 10000.).round() as i32;
    rsx! {
        style { {include_str!("../../tauri/web/reader.css")} }
        div {
            id:"reader", tabindex:-1, "data-theme":theme.id(), style:frame::style(theme), class:if fullscreen {"full"}else{""},
            onkeydown:keydown,
            ondragover:move |e|e.prevent_default(),
            ondrop:move |e| {
                e.prevent_default();
                if let Some(file)=e.data_transfer().files().first(){send(Action::Open(file.path()));}
            },
            if !fullscreen {
                frame::TitleBar {title:s.title.clone(),theme}
            }
            if !fullscreen {
                header {
                    button {class:"primary",title:"打开文件 Ctrl+O",onclick:move |_|open(doc),"打开"}
                    button {onclick:move |_|send(Action::Tab(Tab::Recent)),"最近"}
                    button {aria_pressed:s.sidebar,onclick:move |_|send(Action::ToggleSidebar),"侧栏"}
                    button {disabled:!s.loaded,onclick:move |_|send(Action::Chapter(-1)),"上章"}
                    button {disabled:!s.loaded,onclick:move |_|send(Action::Chapter(1)),"下章"}
                    button {disabled:!s.loaded,aria_pressed:s.marked,title:"切换书签 M",onclick:move |_|send(Action::ToggleMark),"{mark_label}"}
                    button {id:"find",title:"全文查找 /",aria_expanded:panel()==Panel::Find,
                        onclick:move |_| if panel()==Panel::Find {toggle(Panel::Find)}else{show_find()},"查找"}
                    button {aria_expanded:panel()==Panel::Settings,onclick:move |_|toggle(Panel::Settings),"排版"}
                    div {class:"group",
                        button {disabled:!s.loaded, title:"自动滚动 F5",onclick:move |_|send(Action::Auto), if s.scrolling {"暂停"}else{"自动滚动"}}
                        if s.scrolling {
                            for cmd in SPEED {
                                button {onclick:move |_|send(cmd.action.clone()),"{cmd.label}"}
                            }
                        }
                    }
                    button {title:"全屏 Ctrl+P",onclick:move |_|{panel.set(Panel::Reading);send(Action::Fullscreen);},"全屏"}
                }
            }
            if editing().is_none() && panel()==Panel::Find {
                form {id:"searchbar",role:"search",onsubmit:move |e|{e.prevent_default();find();},
                    label {r#for:"query","全文查找"}
                    input {
                        id:"query",r#type:"search",value:"{query}",
                        onmounted:move |_|{let _=document::eval("document.getElementById('query').focus()");},
                        oninput:move |e| {query.set(e.value());if query.read().is_empty(){send(Action::Search(String::new()));}},
                        onkeydown:move |e| {
                            e.stop_propagation();
                            if e.is_composing() { return; }
                            if e.key()==Key::Escape {e.prevent_default();toggle(Panel::Find);}
                        }
                    }
                    button {r#type:"submit","查找"}
                    for cmd in MATCHES {
                        button {r#type:"button",title:"{cmd.shortcut}",disabled:!s.enabled(&cmd.action),onclick:move |_|send(cmd.action.clone()),"{cmd.label}"}
                    }
                    button {r#type:"button", title:"收起查找 Esc",onclick:move |_|toggle(Panel::Find),"关闭"}
                }
            }
            if !fullscreen && editing().is_none() && panel()==Panel::Settings {
                nav {id:"settings",aria_label:"排版和阅读设置",
                    button {class:"theme",title:"切换界面主题",onclick:move |_|send(Action::Theme),"主题 · {theme_name}"}
                    for pair in APPEARANCE[..8].chunks_exact(2) {
                        div {class:"group",
                            for cmd in pair {
                                button {onclick:{let action=cmd.action.clone();move |_|send(action.clone())},"{cmd.label}"}
                            }
                        }
                    }
                    button {disabled:s.dynamic,onclick:move |_|send(Action::Background),"纸色"}
                    button {aria_pressed:s.dynamic,class:if s.dynamic {"active"}else{""},onclick:move |_|send(Action::Dynamic),"动态背景"}
                    button {disabled:!s.loaded,title:"章节规则 Ctrl+R",onclick:move |_|editing.set(Some(start_rule())),"章节规则"}
                }
            }
            if let Some(rule)=editing() {
                nav {
                    label { r#for:"regex", "章节正则" }
                    input {
                        id:"regex",onmounted:move |_|{let _=document::eval("document.getElementById('regex').focus()");},value:"{rule}",placeholder:"留空恢复自动识别",oninput:move |e|editing.set(Some(e.value())),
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
            main {
                if !fullscreen && s.sidebar {
                    aside {
                        section {
                            for (label,tab) in [("目录",Tab::Chapters),("书签",Tab::Marks),("结果",Tab::Matches)] {
                                button {aria_pressed:s.tab==tab,class:if s.tab==tab {"active"}else{""},onclick:move |_|send(Action::Tab(tab)),"{label}"}
                            }
                        }
                        SidebarEntries { doc, items:s.items.clone(), selected:s.selected }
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
                }
                article {
                    id:"paper",tabindex:0,style:"{style}",aria_label:"正文",
                    onmounted:move |_|focus_paper(),
                    onkeydown:move |e|if e.key().to_string()==" "{e.prevent_default();send(Action::Page(1));},
                    onresize:move |e| {
                        if let Ok(sz)=e.get_content_box_size(){send(Action::Resize{width:sz.width as f32,height:sz.height as f32});}
                    },
                    oncontextmenu:move |e|{e.prevent_default();send(Action::ToggleMark);},
                    onwheel:move |e|{
                        let dy=e.delta().strip_units().y;
                        if dy!=0. {send(Action::Lines(if dy>0.{3}else{-3}));}
                    },
                    div {max_width:"{s.width}px", Page {body:s.body,highlights:s.highlights,active:s.active_hit}}
                }
            }
            if !fullscreen {
                footer {
                    span {"{s.status}"}
                    button {onclick:move |_|send(Action::Page(-1)),"上页"}
                    input {r#type:"range",aria_label:"阅读进度",onkeydown:move |e|if matches!(e.key(),Key::ArrowRight|Key::ArrowLeft|Key::ArrowUp|Key::ArrowDown|Key::Home|Key::End|Key::PageUp|Key::PageDown){e.stop_propagation()},min:"0",max:"10000",value:"{progress}",
                        oninput:move |e|if let Ok(value)=e.value().parse::<f32>(){send(Action::Jump(value/10000.));}}
                    button {onclick:move |_|send(Action::Page(1)),"下页"}
                }
            }
        }
    }
}
