#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#[cfg(target_os = "linux")]
mod drop_x11;
mod fonts;
mod menu;
mod page;
use makepad_widgets::*;
use page::ReadingText;
use txtreader_core::{
    Action as Command, Desktop, Screen, commands as shared, theme::Theme as AppTheme,
};
app_main!(App);

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::shaders::*;

    ReadingPage = {{ReadingText}} {
        width:Fill, height:Fit,
        draw_text:{text_style:<THEME_FONT_REGULAR>{font_size:16.0}}
        mark:{color:#0000}
    }

    App = {{App}} {
        ui: <Root> {
            main = <Window> {
                window:{inner_size:vec2(1120,780),title:"TXTReader · Makepad"}
                body = <SolidView>{
                    flow:Overlay,
                    <View>{
                        flow:Down, padding:12, spacing:10,
                        tools = <View>{
                            height:Fit, spacing:6, align:{y:0.5}
                            open_book=<Button>{text:"打开"}
                            recent=<Button>{text:"最近"}
                            sidebar=<Button>{text:"目录"}
                            prev=<Button>{text:"上章"}
                            next=<Button>{text:"下章"}
                            mark=<Button>{text:"书签"}
                            <View>{width:Fill,height:1}
                            search=<Button>{text:"搜索"}
                            settings=<Button>{text:"排版"}
                            play=<Button>{text:"滚动"}
                            focus=<Button>{text:"全屏"}
                        }
                        find_bar=<View>{
                            visible:false, height:Fit, spacing:6, align:{y:0.5}
                            query=<TextInput>{width:Fill, empty_text:"搜索全文"}
                            find=<Button>{text:"查找"}
                            back=<Button>{text:"上一个"}
                            onward=<Button>{text:"下一个"}
                            close_search=<Button>{text:"关闭查找"}
                        }
                        options = <View>{
                            visible:false,height:Fit, flow:Down, spacing:6,
                            <View>{
                                height:Fit, spacing:5,
                                smaller=<Button>{text:"字号 −"} larger=<Button>{text:"字号 +"}
                                tight=<Button>{text:"行距 −"} loose=<Button>{text:"行距 +"}
                                compact=<Button>{text:"字距 −"} spread=<Button>{text:"字距 +"}
                                narrow=<Button>{text:"收窄"} wide=<Button>{text:"加宽"}
                            }
                            <View>{
                                height:Fit, spacing:6,
                                family=<TextInput>{width:Fill,empty_text:"系统字体名称，留空恢复默认"}
                                apply_font=<Button>{text:"应用字体"}
                            }
                            <View>{
                                height:Fit, spacing:6,
                                theme_switch=<Button>{text:"主题"}
                                paper=<Button>{text:"纸色"} dynamic=<Button>{text:"动态背景"}
                                rule=<TextInput>{width:Fill,empty_text:"章节正则，留空使用默认规则"}
                                apply=<Button>{text:"应用规则"}
                            }
                        }
                        <View>{
                            spacing:12,align:{x:0.5}
                            side=<SolidView>{
                                width:245, flow:Down, spacing:8,align:{y:0.5}
                                welcome=<View>{
                                    height:Fit,flow:Down,spacing:12,margin:{top:36,bottom:12},
                                    welcome_title=<Label>{text:"开始阅读",draw_text:{text_style:{font_size:24.0}}}
                                    welcome_hint=<Label>{text:"选择一本 txt 小说开始阅读。"}
                                    welcome_open=<Button>{text:"打开文件"}
                                }
                                tabs=<View>{
                                    height:Fit,spacing:3,
                                    chapters=<Button>{text:"目录"} marks=<Button>{text:"书签"} matches=<Button>{text:"搜索"}
                                }
                                entries=<View>{
                                    flow:Down,spacing:8,
                                    recent_header=<View>{height:Fit,welcome_recent=<Label>{text:"最近阅读"}}
                                    empty_hint=<Label>{width:Fill, height:Fit, draw_text:{wrap:Word}}
                                    list=<PortalList>{
                                        Row=<View>{height:Fit,padding:2,entry=<Button>{width:Fill, height:Fit,flow:RightWrap,label_walk:{width:Fill,height:Fit}}}
                                    }
                                    <View>{
                                        height:Fit,spacing:3,
                                        up=<Button>{text:"上组"} down=<Button>{text:"下组"} remove=<Button>{text:"删除书签"} clear=<Button>{text:"清空最近"}
                                    }
                                }
                            }
                            sheet=<SolidView>{
                                draw_bg:{color:#faf7ee}
                                padding:{left:24,right:24},align:{x:0.5}
                                column=<View>{
                                    clip_x:true,clip_y:true,align:{x:0.5}
                                    body_text=<ReadingPage>{}
                                }
                            }
                        }
                        footer=<View>{
                            height:Fit,spacing:6,align:{y:0.5}
                            status=<Label>{width:Fill,draw_text:{wrap:Ellipsis}}
                            first=<Button>{text:"卷首"} page_up=<Button>{text:"上页"}
                            slower=<Button>{text:"减速"} faster=<Button>{text:"加速"} page_down=<Button>{text:"下页"} last=<Button>{text:"卷尾"}
                            result=<Label>{}
                            progress=<Label>{}
                        }
                    }
                    reading_menu=<SolidView>{
                        visible:false, abs_pos:vec2(0,0), width:144, height:Fit,
                        flow:Down, padding:5, spacing:3,
                        menu_mark=<Button>{width:Fill, height:32, text:"添加书签"}
                        menu_list=<Button>{width:Fill, height:32, text:"书签列表"}
                        menu_copy=<Button>{width:Fill, height:32, text:"复制"}
                    }
                }
            }
        }
    }
}

#[derive(Live, LiveHook)]
pub struct App {
    #[live]
    ui: WidgetRef,
    #[rust]
    reader: Option<Desktop>,
    #[rust]
    snapshot: Option<Screen>,
    #[rust]
    timer: Timer,
    #[rust]
    options: bool,
    #[rust]
    focus_input: Option<LiveId>,
    #[rust]
    unmapped_key: bool,
    #[rust]
    searching: bool,
    #[rust]
    paper_size: DVec2,
    #[rust]
    layout_frame: NextFrame,
    #[rust]
    menu: Option<menu::ReadingMenu>,
}

impl LiveRegister for App {
    fn live_register(cx: &mut Cx) {
        makepad_widgets::live_design(cx);
    }
}

fn color(value: u32) -> Vec4 {
    vec4(
        (value >> 16) as f32 / 255.,
        ((value >> 8) & 255) as f32 / 255.,
        (value & 255) as f32 / 255.,
        1.,
    )
}

fn commands() -> impl IntoIterator<Item = (&'static [LiveId; 1], Command)> {
    use Command::*;
    [
        (id!(theme_switch), Theme),
        (id!(sidebar), ToggleSidebar),
        (id!(recent), Tab(txtreader_core::Tab::Recent)),
        (id!(prev), Chapter(-1)),
        (id!(next), Chapter(1)),
        (id!(mark), ToggleMark),
        (id!(back), shared::MATCHES[0].action.clone()),
        (id!(onward), shared::MATCHES[1].action.clone()),
        (id!(smaller), Font(-1)),
        (id!(larger), Font(1)),
        (id!(tight), Spacing(-1)),
        (id!(loose), Spacing(1)),
        (id!(compact), LetterSpacing(-1)),
        (id!(spread), LetterSpacing(1)),
        (id!(narrow), Width(-1)),
        (id!(wide), Width(1)),
        (id!(paper), Background),
        (id!(dynamic), Dynamic),
        (id!(slower), Speed(-1)),
        (id!(faster), Speed(1)),
        (id!(clear), ClearRecent),
        (id!(chapters), Tab(txtreader_core::Tab::Chapters)),
        (id!(marks), Tab(txtreader_core::Tab::Marks)),
        (id!(matches), Tab(txtreader_core::Tab::Matches)),
        (id!(up), ListPage(-1)),
        (id!(down), ListPage(1)),
        (id!(remove), DeleteMark),
        (id!(first), Home),
        (id!(page_up), Page(-1)),
        (id!(play), Auto),
        (id!(page_down), Page(1)),
        (id!(last), End),
        (id!(focus), Fullscreen),
    ]
}

fn style_button(cx: &mut Cx, button: &ButtonRef, theme: AppTheme, selected: bool) {
    let p = theme.palette();
    let base = color(if selected { p.accent } else { p.base });
    let text = color(if selected { p.accent_text } else { p.text });
    let hover = if selected { base } else { color(p.hover) };
    let down = if selected { base } else { color(p.selected) };
    let border = color(p.border);
    let accent = color(p.accent);
    let muted = color(p.muted);
    let disabled = color(p.window);
    let radius: f32 = match theme {
        AppTheme::MacOs => 8.,
        AppTheme::Xp => 2.,
        _ => 4.,
    };
    button.apply_over(cx,live!{
        draw_bg:{
            color:(base),color_hover:(hover),color_focus:(base),color_down:(down),color_disabled:(disabled),
            border_radius:(radius),border_color_1:(border),border_color_2:(border),
            border_color_1_hover:(accent),border_color_2_hover:(accent),
            border_color_1_focus:(accent),border_color_2_focus:(accent)
        },
        draw_text:{color:(text),color_hover:(text),color_focus:(text),color_down:(text),color_disabled:(muted)}
    });
}

impl App {
    fn apply_theme(&self, cx: &mut Cx, theme: AppTheme, loaded: bool, width: f32) {
        let p = theme.palette();
        let window = color(p.window);
        let sidebar = color(p.sidebar);
        let text = color(p.text);
        let muted = color(p.muted);
        let base = color(p.base);
        let accent = color(p.accent);
        let border = color(p.border);
        let selected = color(p.selected);
        self.ui
            .view(id!(body))
            .apply_over(cx, live! {draw_bg:{color:(window)}});
        let side_width = if loaded { f64::from(width) } else { 440. };
        let side_color = if loaded { sidebar } else { window };
        self.ui
            .view(id!(side))
            .apply_over(cx, live! {width:(side_width),draw_bg:{color:(side_color)}});
        self.ui
            .view(id!(reading_menu))
            .apply_over(cx, live! {draw_bg:{color:(sidebar)}});
        for id in [id!(status), id!(result), id!(progress), id!(empty_hint)] {
            self.ui
                .label(id)
                .apply_over(cx, live! {draw_text:{color:(muted)}});
        }
        self.ui
            .button(id!(theme_switch))
            .set_text(cx, &format!("主题 · {}", theme.name()));
        self.ui
            .label(id!(welcome_title))
            .apply_over(cx, live! {draw_text:{color:(text)}});
        self.ui
            .label(id!(welcome_hint))
            .apply_over(cx, live! {draw_text:{color:(muted)}});
        self.ui
            .label(id!(welcome_recent))
            .apply_over(cx, live! {draw_text:{color:(text)}});
        style_button(cx, &self.ui.button(id!(welcome_open)), theme, true);
        for (id, action) in commands() {
            style_button(
                cx,
                &self.ui.button(id),
                theme,
                matches!(action, Command::Theme),
            );
        }
        for id in [
            id!(open_book),
            id!(settings),
            id!(find),
            id!(search),
            id!(close_search),
            id!(apply),
            id!(apply_font),
            id!(menu_mark),
            id!(menu_list),
            id!(menu_copy),
        ] {
            style_button(cx, &self.ui.button(id), theme, false);
        }
        for id in [id!(query), id!(rule), id!(family)] {
            self.ui.text_input(id).apply_over(cx,live!{
                draw_bg:{
                    color:(base),color_hover:(base),color_empty:(base),color_focus:(base),color_down:(base),
                    border_color_1:(border),border_color_2:(border),border_color_1_empty:(border),border_color_2_empty:(border),
                    border_color_1_focus:(accent),border_color_2_focus:(accent)
                },
                draw_text:{color:(text),color_empty:(muted),color_hover:(text),color_focus:(text),color_down:(text)},
                draw_cursor:{color:(text)},
                draw_selection:{color:(selected),color_focus:(selected),color_hover:(selected),color_down:(selected)}
            });
        }
    }

    fn refresh(&mut self, cx: &mut Cx) {
        let Some(reader) = self.reader.as_ref() else {
            return;
        };
        let state = reader.screen();
        let fullscreen_changed = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.fullscreen != state.fullscreen);
        if fullscreen_changed {
            self.searching = false;
            self.options = false;
            self.ui.view(id!(sheet)).set_key_focus(cx);
        }
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        if fullscreen_changed {
            use makepad_platform::os::linux::x11::xlib_app::get_xlib_app_global;
            // Makepad 1.0 ignores FullscreenWindow on X11. This app owns one window.
            let mut windows = get_xlib_app_global().window_map.keys().copied();
            if let (Some(id), None) = (windows.next(), windows.next())
                && let Ok(xid) = u32::try_from(id)
                && let Err(error) = txtreader_core::x11::set_fullscreen(xid, state.fullscreen)
            {
                eprintln!("切换全屏失败，{error}");
            }
        }
        if self
            .menu
            .as_ref()
            .is_some_and(|m| m.revision != state.body_revision || !state.loaded)
        {
            self.close_menu(cx);
        }
        if self
            .snapshot
            .as_ref()
            .is_none_or(|s| s.font_family != state.font_family)
        {
            self.ui
                .text_input(id!(family))
                .set_text(cx, &state.font_family);
        }
        if self
            .snapshot
            .as_ref()
            .is_none_or(|s| s.book_revision != state.book_revision)
        {
            self.ui.text_input(id!(query)).set_text(cx, &state.query);
            self.ui.text_input(id!(rule)).set_text(cx, &state.rule);
            if self.snapshot.is_some() {
                self.searching = false;
                self.focus_input = None;
                self.ui.view(id!(sheet)).set_key_focus(cx);
            }
        }
        if self
            .snapshot
            .as_ref()
            .is_none_or(|s| s.theme != state.theme || s.loaded != state.loaded)
        {
            self.apply_theme(cx, state.theme, state.loaded, state.sidebar_width);
        }
        for (id, action) in commands() {
            self.ui.button(id).set_enabled(cx, state.enabled(&action));
        }
        self.ui.button(id!(search)).set_enabled(cx, state.loaded);
        self.ui.button(id!(sidebar)).set_enabled(cx, state.loaded);
        self.ui.button(id!(recent)).set_visible(cx, state.loaded);
        self.ui.button(id!(mark)).set_text(cx, state.mark_label());
        self.ui
            .button(id!(clear))
            .set_text(cx, &state.clear_label());
        self.ui
            .button(id!(clear))
            .set_visible(cx, state.enabled(&Command::ClearRecent));
        self.ui
            .button(id!(remove))
            .set_visible(cx, state.tab == txtreader_core::Tab::Marks);
        for id in [id!(up), id!(down)] {
            self.ui.button(id).set_visible(cx, state.paged());
        }
        for id in [id!(slower), id!(faster)] {
            self.ui.button(id).set_visible(cx, state.scrolling);
        }
        self.ui.view(id!(find_bar)).set_visible(cx, self.searching);
        self.ui
            .view(id!(side))
            .set_visible(cx, !state.loaded || state.sidebar);
        self.ui.view(id!(tabs)).set_visible(cx, state.loaded);
        self.ui
            .label(id!(empty_hint))
            .set_text(cx, state.empty_hint);
        self.ui
            .label(id!(empty_hint))
            .set_visible(cx, !state.empty_hint.is_empty());
        self.ui.view(id!(entries)).set_visible(cx, state.sidebar);
        self.ui.view(id!(tools)).set_visible(cx, !state.fullscreen);
        for id in [id!(welcome), id!(recent_header)] {
            self.ui.view(id).set_visible(cx, !state.loaded);
        }
        self.ui.view(id!(sheet)).set_visible(cx, state.loaded);
        self.ui.view(id!(footer)).set_visible(
            cx,
            !state.fullscreen && (state.loaded || !state.status.is_empty()),
        );
        self.ui.view(id!(options)).set_visible(cx, self.options);
        self.ui
            .label(id!(status))
            .set_text(cx, &state.chapter_label);
        self.ui.label(id!(result)).set_text(cx, &state.search_label);
        self.ui
            .label(id!(progress))
            .set_text(cx, &state.progress_label);
        self.ui
            .button(id!(play))
            .set_text(cx, if state.scrolling { "暂停" } else { "滚动" });
        let paper = color(state.paper);
        let margin = (f64::from(state.font_size) * 0.8).min(40.);
        self.ui.view(id!(sheet)).apply_over(
            cx,
            live! {draw_bg:{color:(paper)},padding:{left:(margin),right:(margin)}},
        );
        if let Some(mut body) = self.ui.widget(id!(body_text)).borrow_mut::<ReadingText>() {
            body.update(&state);
        }
        if !self.timer.is_empty()
            && self
                .snapshot
                .as_ref()
                .is_some_and(|s| s.scrolling != state.scrolling)
        {
            cx.stop_timer(std::mem::replace(&mut self.timer, Timer::empty()));
        }
        if state.dynamic || state.scrolling || state.busy {
            if self.timer.is_empty() {
                self.timer = cx.start_interval(if state.scrolling { 1. / 60. } else { 0.1 });
            }
        } else if !self.timer.is_empty() {
            cx.stop_timer(std::mem::replace(&mut self.timer, Timer::empty()));
        }
        self.snapshot = Some(state);
        self.ui.redraw(cx);
    }

    fn run(&mut self, cx: &mut Cx, command: Command) {
        if let Some(reader) = &mut self.reader {
            reader.dispatch(command);
        }
        self.refresh(cx);
    }

    fn open(&mut self, cx: &mut Cx) {
        if let Some(path) = rfd::FileDialog::new().pick_file() {
            self.run(cx, Command::Open(path));
        }
    }

    fn show_search(&mut self, cx: &mut Cx) {
        self.searching = true;
        self.focus_input = Some(live_id!(query));
        self.refresh(cx);
    }

    fn close_search(&mut self, cx: &mut Cx) {
        self.searching = false;
        self.focus_input = None;
        self.ui.text_input(id!(query)).set_text(cx, "");
        self.ui.view(id!(sheet)).set_key_focus(cx);
        self.run(cx, Command::Search(String::new()));
    }

    fn actions(&mut self, cx: &mut Cx, a: &Actions) {
        use Command::*;
        if self.menu_action(cx, a) {
            return;
        }
        if self.ui.button(id!(open_book)).clicked(a) || self.ui.button(id!(welcome_open)).clicked(a)
        {
            self.open(cx);
            return;
        }
        if self.ui.button(id!(settings)).clicked(a) {
            self.options = !self.options;
            self.refresh(cx);
            return;
        }
        if self.ui.button(id!(search)).clicked(a) {
            self.show_search(cx);
            return;
        }
        if self.ui.button(id!(close_search)).clicked(a) {
            self.close_search(cx);
            return;
        }
        if self
            .ui
            .text_input(id!(query))
            .changed(a)
            .is_some_and(|text| text.is_empty())
        {
            self.run(cx, Search(String::new()));
        }
        if self.ui.button(id!(find)).clicked(a)
            || self.ui.text_input(id!(query)).returned(a).is_some()
        {
            let query = self.ui.text_input(id!(query)).text();
            self.searching = self
                .snapshot
                .as_ref()
                .is_some_and(|s| shared::keep_search_open(s.fullscreen, &query));
            self.run(cx, Search(query));
            self.ui.view(id!(sheet)).set_key_focus(cx);
            return;
        }
        if self.ui.button(id!(apply)).clicked(a)
            || self.ui.text_input(id!(rule)).returned(a).is_some()
        {
            self.ui.view(id!(sheet)).set_key_focus(cx);
            self.run(cx, Rule(self.ui.text_input(id!(rule)).text()));
            return;
        }
        if self.ui.button(id!(apply_font)).clicked(a)
            || self.ui.text_input(id!(family)).returned(a).is_some()
        {
            let name = self.ui.text_input(id!(family)).text().trim().to_owned();
            if fonts::available(&name) {
                self.ui.view(id!(sheet)).set_key_focus(cx);
                self.run(cx, FontFamily(name));
            } else {
                self.ui
                    .label(id!(status))
                    .set_text(cx, "找不到该字体，请检查字体名称");
                self.ui.text_input(id!(family)).set_key_focus(cx);
            }
            return;
        }
        for (id, cmd) in commands() {
            if self.ui.button(id).clicked(a) {
                self.run(cx, cmd);
                return;
            }
        }
        for (i, item) in self.ui.portal_list(id!(list)).items_with_actions(a) {
            if item.button(id!(entry)).clicked(a) {
                self.run(cx, Item(i));
                cx.set_key_focus(self.ui.portal_list(id!(list)).area());
                return;
            }
        }
    }

    fn key(&mut self, cx: &mut Cx, key: &KeyEvent) {
        use KeyCode::*;
        let ctrl = key.modifiers.control || key.modifiers.logo;
        if key.key_code == Escape {
            self.ui.view(id!(sheet)).set_key_focus(cx);
            if self.searching && self.snapshot.as_ref().is_some_and(|s| !s.clear_pending) {
                self.searching = false;
                self.focus_input = None;
                self.refresh(cx);
                return;
            }
            self.options = false;
        } else {
            let editing_options = self.options
                && (cx.has_key_focus(self.ui.text_input(id!(rule)).area())
                    || cx.has_key_focus(self.ui.text_input(id!(family)).area()));
            let editing_query =
                self.searching && cx.has_key_focus(self.ui.text_input(id!(query)).area());
            let shortcut = matches!(
                (ctrl, key.key_code),
                (true, KeyO | KeyP | KeyR) | (false, F5 | F11)
            );
            if editing_options || (editing_query && !shortcut) {
                return;
            }
        }
        let name = match key.key_code {
            KeyO if ctrl => {
                self.open(cx);
                return;
            }
            KeyR if ctrl => {
                self.options = true;
                self.focus_input = Some(live_id!(rule));
                self.refresh(cx);
                return;
            }
            Slash => {
                self.show_search(cx);
                return;
            }
            KeyM => "m",
            KeyJ => "j",
            KeyK => "k",
            KeyG => "g",
            KeyN => "n",
            KeyD => "d",
            KeyU => "u",
            KeyF => "f",
            KeyB => "b",
            KeyP => "p",
            LBracket => "[",
            RBracket => "]",
            Quote => "'",
            Escape => "escape",
            F5 => "f5",
            F11 => "f11",
            Delete => {
                if !key.is_repeat
                    && !ctrl
                    && cx.has_key_focus(self.ui.portal_list(id!(list)).area())
                {
                    self.run(cx, Command::DeleteMark);
                }
                return;
            }
            PageUp => "pageup",
            PageDown => "pagedown",
            Home => "home",
            End => "end",
            ArrowUp => "up",
            ArrowDown => "down",
            Space => " ",
            _ => return,
        };
        if let Some(reader) = &mut self.reader {
            if key.is_repeat && txtreader_core::commands::toggle_shortcut(name, ctrl) {
                return;
            }
            reader.key(name, ctrl, key.modifiers.shift);
        }
        self.refresh(cx);
        if name == "'" && !ctrl {
            cx.set_key_focus(self.ui.portal_list(id!(list)).area());
        }
    }
}

impl AppMain for App {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event) {
        if self.layout_frame.is_event(event).is_some() {
            self.ui.redraw(cx);
        }
        if self.menu_event(cx, event) {
            return;
        }
        match event {
            Event::Startup => {
                self.reader = Some(Desktop::new());
                self.refresh(cx);
            }
            Event::Drag(e) if matches!(e.items.first(), Some(DragItem::FilePath { .. })) => {
                *e.response.lock().unwrap() = DragResponse::Copy;
            }
            Event::Drop(e) => {
                if let Some(DragItem::FilePath { path, .. }) = e.items.first() {
                    self.run(cx, Command::DropFile(path.into()));
                }
            }
            #[cfg(target_os = "linux")]
            Event::Signal => {
                if let Some(path) = cx.global::<drop_x11::Drops>().take() {
                    self.run(cx, Command::DropFile(path));
                }
            }
            Event::Draw(e) => {
                #[cfg(target_os = "linux")]
                {
                    use makepad_platform::os::linux::x11::xlib_app::get_xlib_app_global;
                    if let Some(id) = get_xlib_app_global().window_map.keys().next()
                        && let Ok(xid) = u32::try_from(*id)
                    {
                        cx.global::<drop_x11::Drops>().listen(xid);
                        #[cfg(feature = "tray")]
                        if let (Some(reader), Some(screen)) = (&self.reader, &self.snapshot) {
                            cx.global::<txtreader_core::tray::host::Reporter>()
                                .update(xid, reader, screen);
                        }
                    }
                }
                let mut draw = CxDraw::new(cx, e);
                let cx = &mut Cx2d::new(&mut draw);
                while let Some(step) = self.ui.draw(cx, &mut Scope::empty()).step() {
                    if let Some(mut list) = step.borrow_mut::<PortalList>()
                        && let Some(state) = &self.snapshot
                    {
                        list.set_item_range(cx, 0, state.items.len());
                        while let Some(i) = list.next_visible_item(cx) {
                            if let Some(title) = state.items.get(i) {
                                let row = list.item(cx, i, live_id!(Row));
                                style_button(
                                    cx,
                                    &row.button(id!(entry)),
                                    state.theme,
                                    state.selected == Some(i),
                                );
                                row.button(id!(entry)).set_text(cx, title);
                                row.draw_all(cx, &mut Scope::empty());
                            }
                        }
                    }
                }
                // A hidden field only receives its focusable area during the first visible draw.
                if let Some(id) = self.focus_input.take() {
                    let field = self.ui.text_input(&[id]);
                    field.set_key_focus(cx);
                    if let Some(mut input) = field.borrow_mut() {
                        input.select_all(cx);
                    }
                }
                let size = self.ui.view(id!(column)).area().rect(cx).size;
                if size.x > 0. && size.y > 0. && size != self.paper_size {
                    self.paper_size = size;
                    self.layout_frame = cx.new_next_frame();
                    self.run(
                        cx,
                        Command::Resize {
                            width: size.x as f32,
                            height: size.y as f32,
                        },
                    );
                } else if self.reader.as_ref().is_some_and(Desktop::needs_reflow) {
                    self.layout_frame = cx.new_next_frame();
                    self.run(cx, Command::Tick);
                }
                return;
            }
            Event::Actions(a) => self.actions(cx, a),
            Event::KeyDown(key) => {
                self.unmapped_key = key.key_code == KeyCode::Unknown;
                self.key(cx, key);
            }
            // Makepad 1.0 reports the X11 apostrophe as Unknown before sending its text.
            Event::TextInput(text)
                if std::mem::take(&mut self.unmapped_key)
                    && !text.was_paste
                    && text.input == "'" =>
            {
                self.key(
                    cx,
                    &KeyEvent {
                        key_code: KeyCode::Quote,
                        ..KeyEvent::default()
                    },
                );
            }
            Event::Scroll(e)
                if e.scroll.y != 0. && self.ui.view(id!(sheet)).area().rect(cx).contains(e.abs) =>
            {
                self.run(cx, Command::Lines(if e.scroll.y > 0. { 3 } else { -3 }));
                return;
            }
            Event::Shutdown => self.reader = None,
            Event::WindowCloseRequested(_) => {
                if let Some(reader) = &mut self.reader {
                    reader.flush();
                }
            }
            _ if self.timer.is_event(event).is_some() => self.run(cx, Command::Tick),
            _ => {}
        }
        self.ui.handle_event(cx, event, &mut Scope::empty());
    }
}
fn main() -> std::process::ExitCode {
    #[cfg(all(target_os = "linux", feature = "tray"))]
    if let Some(status) = txtreader_core::tray::host::run_if_available() {
        return status;
    }
    app_main();
    std::process::ExitCode::SUCCESS
}
