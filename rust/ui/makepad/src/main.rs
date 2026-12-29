#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#[cfg(target_os = "linux")]
mod chrome;
#[cfg(target_os = "linux")]
mod drop_x11;
mod fonts;
mod menu;
mod page;
mod recent;
mod toolbar;
use makepad_widgets::*;
use page::ReadingText;
use txtreader_core::{
    Action as Command, Desktop, Screen, commands as shared, theme::Theme as AppTheme, toolbar::Tool,
};
app_main!(App);
type IconState = std::cell::Cell<Option<(AppTheme, u32, bool, bool, bool, bool)>>;

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::shaders::*;

    ReadingPage = {{ReadingText}} {
        width:Fill, height:Fit,
        draw_text:{text_style:<THEME_FONT_REGULAR>{font_size:16.0}}
        mark:{color:#0000}
    }

    ToolCell = <View> {
        width:28,height:30,flow:Overlay,align:{x:0.5,y:0.5}
        command=<Button>{
            width:Fill,height:Fill,margin:0,padding:0,spacing:0
            draw_bg:{border_size:0.0,border_radius:3.0}
            draw_text:{text_style:{font_size:9.75}}
        }
        glyph=<Image>{width:18,height:18,fit:Stretch,visible:false}
    }
    Divider=<SolidView>{width:1,height:17,margin:{left:3,right:4}}

    WindowButton = <Button> {
        abs_pos:vec2(0,0),width:24,height:24,padding:0,margin:0,spacing:0
        draw_text:{text_style:{font_size:12.0}}
        draw_bg:{
            uniform traffic: 0.0
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size)
                let c = mix(self.color, self.color_hover, max(self.hover,self.down))
                if self.traffic > 0.5 {
                    sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, 6.5)
                    sdf.fill_keep(c)
                    sdf.stroke(#0004, 0.8)
                } else {
                    sdf.box(0.5,0.5,self.rect_size.x-1.,self.rect_size.y-1.,self.border_radius)
                    sdf.fill_keep(c)
                    sdf.stroke(self.border_color_1,self.border_size)
                }
                return sdf.result
            }
        }
    }
    App = {{App}} {
        ui: <Root> {
            main = <Window> {
                window:{inner_size:vec2(1024,768),title:"TXT 小说阅读器"}
                body = <SolidView>{
                    flow:Overlay,
                    <View>{
                        flow:Down
                        titlebar=<SolidView>{
                            visible:false,flow:Overlay,height:36,
                            draw_bg:{
                                uniform middle: #fff
                                uniform bottom: #fff
                                fn pixel(self) -> vec4 {
                                    return mix(mix(self.color,self.middle,min(1.,self.pos.y * 10.)), self.bottom, self.pos.y)
                                }
                            }
                            title_space=<View>{align:{x:0.0,y:0.5},book_title=<Label>{width:Fit,height:Fit,draw_text:{wrap:Ellipsis}}}
                            quit_btn=<WindowButton>{}
                            min_btn=<WindowButton>{}
                            max_btn=<WindowButton>{}
                        }
                        strip=<View>{
                            height:41,padding:{left:6,right:6},align:{y:0.5}
                            tools=<View>{
                                width:Fit,height:Fit,align:{y:0.5}
                                open_book=<ToolCell>{}
                                recent=<ToolCell>{}
                                sidebar=<ToolCell>{}
                                font_divider=<Divider>{}
                                font_picker=<ToolCell>{}
                                larger=<ToolCell>{}
                                smaller=<ToolCell>{}
                                loose=<ToolCell>{}
                                tight=<ToolCell>{}
                                spread=<ToolCell>{}
                                compact=<ToolCell>{}
                                scroll_divider=<Divider>{}
                                play=<ToolCell>{}
                                faster=<ToolCell>{}
                                slower=<ToolCell>{}
                                background_divider=<Divider>{}
                                dynamic=<ToolCell>{}
                                paper=<ToolCell>{}
                                theme_switch=<ToolCell>{}
                            }
                            <View>{width:Fill}
                            query=<TextInput>{width:112,height:26,margin:0,padding:{left:6,right:6},empty_text:"搜索..."}
                            navigation=<View>{
                                width:Fit,height:Fit
                                back=<ToolCell>{}
                                onward=<ToolCell>{}
                            }
                        }
                        font_editor=<View>{
                            visible:false,height:Fit,spacing:6
                            family=<TextInput>{width:Fill,empty_text:"字体名称，留空恢复默认"}
                            apply_font=<Button>{text:"设置字体"}
                            cancel_font=<Button>{text:"取消"}
                        }
                        rule_editor=<View>{
                            visible:false,height:Fit,spacing:6,
                            rule=<TextInput>{width:Fill,empty_text:"章节正则，留空不修改"}
                            apply=<Button>{text:"应用规则"}
                            cancel_rule=<Button>{text:"取消"}
                        }
                        <View>{
                            spacing:1,align:{x:0.5}
                            side=<SolidView>{
                                width:245, flow:Down, spacing:2
                                tabs=<View>{
                                    height:Fit,spacing:3,
                                    chapters=<Button>{text:"目录"} marks=<Button>{text:"书签"} matches=<Button>{text:"搜索"}
                                }
                                entries=<View>{
                                    flow:Down,spacing:2,
                                    empty_panel=<View>{
                                        height:Fit
                                        empty_hint=<Label>{width:Fill, height:Fit, draw_text:{wrap:Word}}
                                    }
                                    list=<PortalList>{
                                        Row=<View>{height:Fit,padding:2,entry=<Button>{width:Fill, height:Fit,align:{x:0,y:0.5},draw_text:{wrap:Word},label_walk:{width:Fill,height:Fit}}}
                                    }
                                    <View>{
                                        height:Fit,spacing:3,
                                        up=<Button>{text:"上组"} down=<Button>{text:"下组"} remove=<Button>{text:"删除书签"} clear=<Button>{text:"清空最近"}
                                    }
                                }
                            }
                            splitter=<SolidView>{width:6}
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
                            height:31,spacing:6,align:{y:0.5},padding:{left:8,right:8}
                            status=<Label>{width:Fill,draw_text:{wrap:Ellipsis}}
                            result=<Label>{}
                            progress=<Label>{}
                        }
                    }
                    toolbar_hint=<SolidView>{
                        visible:false,abs_pos:vec2(0,0),width:Fit,height:Fit,padding:6
                        tip=<Label>{}
                    }
                    recent_menu=<SolidView>{
                        visible:false,abs_pos:vec2(0,0),width:320,height:70,padding:5
                        recent_list=<PortalList>{
                            RecentRow=<View>{height:30,file=<Button>{width:Fill,height:30,align:{x:0,y:0.5},draw_text:{wrap:Ellipsis}}}
                        }
                    }
                    recent_path=<SolidView>{
                        visible:false,abs_pos:vec2(0,0),width:306,height:Fit,padding:6
                        path_hint=<Label>{width:Fill,height:Fit,draw_text:{wrap:Word}}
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
    editing_rule: bool,
    #[rust]
    editing_font: bool,
    #[rust]
    toolbar_width: u32,
    #[rust]
    toolbar_icons: IconState,
    #[rust]
    hovered: Option<Tool>,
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
    #[rust]
    recent_menu: Option<recent::RecentMenu>,
    #[rust]
    resizing_sidebar: bool,
    #[rust]
    hovered_item: Option<usize>,
    #[rust]
    chrome: Option<Result<u32, ()>>,
    #[rust]
    inactive: bool,
    #[rust]
    drag_response: Option<std::rc::Rc<std::cell::Cell<WindowDragQueryResponse>>>,
}

impl LiveRegister for App {
    fn live_register(cx: &mut Cx) {
        fonts::init_layout_cache(cx);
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
        (id!(clear), ClearRecent),
        (id!(chapters), Tab(txtreader_core::Tab::Chapters)),
        (id!(marks), Tab(txtreader_core::Tab::Marks)),
        (id!(matches), Tab(txtreader_core::Tab::Matches)),
        (id!(up), ListPage(-1)),
        (id!(down), ListPage(1)),
        (id!(remove), DeleteMark),
    ]
}

fn style_entry(cx: &mut Cx, button: &ButtonRef, state: &Screen, selected: bool) {
    let p = state.theme.reader_palette(state.paper, state.ink);

    let classic = matches!(state.theme, AppTheme::MacOs | AppTheme::Xp);
    let bg = color(if selected && classic {
        p.accent
    } else if selected {
        p.selected
    } else {
        p.sidebar
    });
    let ink = color(if selected && classic {
        p.accent_text
    } else if selected {
        p.accent
    } else {
        p.text
    });
    let hover = if selected { bg } else { color(p.hover) };
    button.apply_over(cx,live!{
        padding:{top:7,bottom:7,left:5,right:5}
        draw_bg:{border_size:0.0,border_radius:3.0,color:(bg),color_hover:(hover),color_focus:(bg),color_down:(hover)}
        draw_text:{color:(ink),color_hover:(ink),color_focus:(ink),color_down:(ink)}
    });
}

fn style_button(cx: &mut Cx, button: &ButtonRef, state: &Screen) {
    let p = state.theme.reader_palette(state.paper, state.ink);
    let base = color(p.base);
    let text = color(p.text);
    let hover = color(p.hover);
    let down = color(p.selected);
    let border = color(p.border);
    let accent = color(p.accent);
    let muted = color(p.muted);
    let disabled = color(p.window);
    let radius: f32 = match state.theme {
        AppTheme::MacOs => 8.,
        AppTheme::Xp => 2.,
        _ => 4.,
    };
    button.apply_over(cx,live!{
        padding:{top:7,bottom:7,left:4,right:4},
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
    fn apply_theme(&self, cx: &mut Cx, state: &Screen) {
        let p = state.theme.reader_palette(state.paper, state.ink);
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

        let side_color = if state.loaded { sidebar } else { window };
        self.ui
            .view(id!(side))
            .apply_over(cx, live! {draw_bg:{color:(side_color)}});
        self.ui
            .view(id!(reading_menu))
            .apply_over(cx, live! {draw_bg:{color:(sidebar)}});
        self.ui
            .view(id!(recent_menu))
            .apply_over(cx, live! {draw_bg:{color:(sidebar)}});
        self.ui
            .view(id!(splitter))
            .apply_over(cx, live! {draw_bg:{color:(border)}});
        self.ui
            .view(id!(recent_path))
            .apply_over(cx, live! {draw_bg:{color:(base)}});
        self.ui
            .label(id!(path_hint))
            .apply_over(cx, live! {draw_text:{color:(text)}});
        for id in [id!(status), id!(result), id!(progress), id!(empty_hint)] {
            self.ui
                .label(id)
                .apply_over(cx, live! {draw_text:{color:(muted)}});
        }
        for (id, _) in commands() {
            style_button(cx, &self.ui.button(id), state);
        }
        for id in [
            id!(cancel_font),
            id!(cancel_rule),
            id!(apply),
            id!(apply_font),
            id!(menu_mark),
            id!(menu_list),
            id!(menu_copy),
        ] {
            style_button(cx, &self.ui.button(id), state);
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
            self.editing_rule = false;
            self.editing_font = false;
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
            self.hide_recent(cx);
            self.ui.text_input(id!(query)).set_text(cx, &state.query);
            if self.snapshot.is_some() {
                self.searching = false;
                self.editing_rule = false;
                self.focus_input = None;
                self.ui.view(id!(sheet)).set_key_focus(cx);
            }
        }
        let palette_changed = self.snapshot.as_ref().is_none_or(|s| {
            s.theme != state.theme
                || s.loaded != state.loaded
                || (state.theme == AppTheme::Light && (s.paper, s.ink) != (state.paper, state.ink))
        });
        #[cfg(target_os = "linux")]
        {
            let title_changed = self
                .snapshot
                .as_ref()
                .is_none_or(|s| s.title != state.title);
            if title_changed {
                self.sync_title(&state.title);
            }
            if palette_changed || fullscreen_changed || title_changed {
                self.update_caption(cx, &state);
            }
        }
        if palette_changed {
            self.apply_theme(cx, &state);
        }
        for (id, action) in commands() {
            self.ui.button(id).set_enabled(cx, state.enabled(&action));
        }
        if palette_changed
            || self.snapshot.as_ref().is_none_or(|s| {
                s.loaded != state.loaded
                    || s.has_matches != state.has_matches
                    || s.dynamic != state.dynamic
                    || s.scrolling != state.scrolling
                    || fullscreen_changed
            })
        {
            self.update_toolbar(cx, &state);
        }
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
        self.ui
            .view(id!(strip))
            .set_visible(cx, !state.fullscreen || self.searching);
        self.ui.view(id!(side)).set_visible(cx, state.sidebar);
        self.ui.view(id!(splitter)).set_visible(cx, state.sidebar);
        if state.sidebar {
            let width = f64::from(txtreader_core::history::sidebar_width(
                state.sidebar_width,
                self.toolbar_width.max(1) as f32 - 6.,
            ));
            self.ui
                .view(id!(side))
                .apply_over(cx, live! {width:(width)});
        }
        self.ui
            .view(id!(tabs))
            .set_visible(cx, state.loaded && state.show_tabs());
        self.ui
            .label(id!(empty_hint))
            .set_text(cx, state.empty_hint);
        self.ui
            .view(id!(empty_panel))
            .set_visible(cx, !state.empty_hint.is_empty());
        self.ui.view(id!(entries)).set_visible(cx, state.sidebar);
        self.ui
            .view(id!(font_editor))
            .set_visible(cx, self.editing_font);
        self.ui.view(id!(footer)).set_visible(
            cx,
            !state.fullscreen && (state.loaded || !state.status.is_empty()),
        );
        self.ui
            .view(id!(rule_editor))
            .set_visible(cx, self.editing_rule);
        self.ui
            .label(id!(status))
            .set_text(cx, &state.chapter_label);
        self.ui.label(id!(result)).set_text(cx, &state.search_label);
        self.ui
            .label(id!(progress))
            .set_text(cx, &state.progress_label);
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
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("文本文件", &["txt"])
            .pick_file()
        {
            self.run(cx, Command::Open(path));
        }
    }

    fn sidebar_event(&mut self, cx: &mut Cx, event: &Event) -> bool {
        if self.snapshot.as_ref().is_none_or(|s| !s.sidebar) {
            self.resizing_sidebar = false;
            return false;
        }
        let splitter = self.ui.view(id!(splitter)).area().rect(cx);
        match event {
            Event::MouseDown(e) if e.button.is_primary() && splitter.contains(e.abs) => {
                self.resizing_sidebar = true;
            }
            Event::MouseMove(e) if self.resizing_sidebar || splitter.contains(e.abs) => {
                cx.set_cursor(MouseCursor::ColResize);
                if self.resizing_sidebar {
                    let left = self.ui.view(id!(side)).area().rect(cx).pos.x;
                    let width = txtreader_core::history::sidebar_width(
                        (e.abs.x - left) as f32,
                        self.toolbar_width as f32 - 6.,
                    );
                    self.run(cx, Command::SidebarWidth(width));
                }
            }
            Event::MouseUp(_) if self.resizing_sidebar => {
                self.resizing_sidebar = false;
                cx.set_cursor(MouseCursor::Default);
            }
            Event::AppLostFocus => {
                self.resizing_sidebar = false;
                return false;
            }
            _ => return false,
        }
        true
    }

    fn show_search(&mut self, cx: &mut Cx) {
        self.searching = true;
        self.focus_input = Some(live_id!(query));
        self.refresh(cx);
    }

    fn actions(&mut self, cx: &mut Cx, a: &Actions) {
        use Command::*;
        if self.menu_action(cx, a) {
            return;
        }
        if let Some(tool) = self.clicked_tool(a) {
            match tool {
                Tool::Open => self.open(cx),
                Tool::Recent => self.show_recent(cx),
                Tool::Font => {
                    self.editing_font = true;
                    self.editing_rule = false;
                    self.focus_input = Some(live_id!(family));
                    self.refresh(cx);
                }
                _ => {
                    if let Some(action) = tool.action() {
                        self.run(cx, action);
                    }
                }
            }
            return;
        }
        if self.ui.button(id!(cancel_font)).clicked(a) {
            self.editing_font = false;
            self.focus_input = None;
            self.ui.view(id!(sheet)).set_key_focus(cx);
            self.refresh(cx);
            return;
        }
        if self.ui.button(id!(cancel_rule)).clicked(a) {
            self.editing_rule = false;
            self.focus_input = None;
            self.ui.view(id!(sheet)).set_key_focus(cx);
            self.refresh(cx);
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
        if self.ui.text_input(id!(query)).returned(a).is_some() {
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
            self.editing_rule = false;
            self.run(cx, Rule(self.ui.text_input(id!(rule)).text()));
            return;
        }
        if self.ui.button(id!(apply_font)).clicked(a)
            || self.ui.text_input(id!(family)).returned(a).is_some()
        {
            let name = self.ui.text_input(id!(family)).text().trim().to_owned();
            if fonts::available(&name) {
                self.editing_font = false;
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
            if self.editing_font {
                self.editing_font = false;
                self.focus_input = None;
                self.refresh(cx);
                return;
            }
            if self.searching && self.snapshot.as_ref().is_some_and(|s| !s.clear_pending) {
                self.searching = false;
                self.focus_input = None;
                self.refresh(cx);
                return;
            }
            if self.editing_rule {
                self.editing_rule = false;
                self.refresh(cx);
                return;
            }
        } else {
            let editing_options = (self.editing_rule
                && cx.has_key_focus(self.ui.text_input(id!(rule)).area()))
                || cx.has_key_focus(self.ui.text_input(id!(family)).area());
            let editing_query = cx.has_key_focus(self.ui.text_input(id!(query)).area());
            let shortcut = matches!(
                (ctrl, key.key_code),
                (true, KeyO | KeyP | KeyR | KeyT) | (false, F5 | F11)
            );
            if (editing_options || editing_query) && !shortcut {
                return;
            }
        }
        let name = match key.key_code {
            KeyO if ctrl => {
                self.open(cx);
                return;
            }
            KeyR if ctrl => {
                if let Some(state) = &self.snapshot {
                    self.ui.text_input(id!(rule)).set_text(cx, &state.rule);
                }
                self.editing_rule = true;
                self.editing_font = false;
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
            KeyT => "t",
            KeyZ => "z",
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

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn wait_after_paint() {
    use makepad_platform::os::{
        cx_native::EventFlow,
        linux::x11::{xlib_app::get_xlib_app_global, xlib_event::XlibEvent},
    };

    let app = get_xlib_app_global();
    let Some(mut callback) = app.event_callback.take() else {
        return;
    };
    let mut last_was_paint = false;
    app.event_callback = Some(Box::new(move |app, event| {
        let paint = matches!(event, XlibEvent::Paint);
        // Give input and timers an immediate follow-up frame.
        let idle = paint && last_was_paint;
        last_was_paint = paint;
        let flow = callback(app, event);
        if idle && flow == EventFlow::Poll && !app.display.is_null() {
            wait_for_x11(app.display_fd);
        }
        flow
    }));
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn wait_for_x11(fd: i32) {
    // Makepad 1.0's Wait includes stdin, which is always ready for /dev/null.
    // Check timers again by the next 8 ms Makepad signal tick.
    let mut display = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: poll borrows exactly one initialized entry for the duration of the call.
    unsafe {
        libc::poll(&mut display, 1, 8);
    }
}

impl AppMain for App {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event) {
        if self.layout_frame.is_event(event).is_some() {
            self.ui.redraw(cx);
        }
        #[cfg(target_os = "linux")]
        self.chrome_event(cx, event);
        self.item_hint(cx, event);
        if self.recent_event(cx, event) || self.sidebar_event(cx, event) {
            return;
        }
        self.toolbar_event(cx, event);
        if self.menu_event(cx, event) {
            return;
        }
        match event {
            Event::Startup => {
                #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
                wait_after_paint();
                fonts::release_font_chunks(cx);
                let reader = Desktop::new();
                reader.on_theme_change(makepad_platform::thread::SignalToUI::set_ui_signal);
                self.reader = Some(reader);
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
            Event::Signal => {
                if self.reader.as_ref().is_some_and(Desktop::busy) {
                    self.run(cx, Command::Tick);
                }
                #[cfg(target_os = "linux")]
                if let Some(path) = cx.global::<drop_x11::Drops>().take() {
                    self.run(cx, Command::DropFile(path));
                }
            }
            Event::Draw(e) => {
                #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
                {
                    use makepad_platform::os::linux::x11::xlib_app::get_xlib_app_global;
                    if let Some(id) = get_xlib_app_global().window_map.keys().next()
                        && let Ok(xid) = u32::try_from(*id)
                    {
                        self.attach_chrome(cx, xid);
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
                    let is_recent =
                        step.widget_uid() == self.ui.widget(id!(recent_list)).widget_uid();
                    if let Some(mut list) = step.borrow_mut::<PortalList>()
                        && let Some(state) = &self.snapshot
                    {
                        if is_recent {
                            if let Some(menu) = &self.recent_menu {
                                menu.draw(cx, &mut list, state);
                            }
                            continue;
                        }
                        list.set_item_range(cx, 0, state.items.len());
                        while let Some(i) = list.next_visible_item(cx) {
                            if let Some(title) = state.items.get(i) {
                                let row = list.item(cx, i, live_id!(Row));
                                style_entry(
                                    cx,
                                    &row.button(id!(entry)),
                                    state,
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
                let width = self.ui.view(id!(body)).area().rect(cx).size.x as u32;
                if width > 0 && width != self.toolbar_width {
                    self.toolbar_width = width;
                    if let Some(screen) = self.snapshot.as_ref() {
                        self.update_toolbar(cx, screen);
                        #[cfg(target_os = "linux")]
                        self.update_caption(cx, screen);
                        let width = f64::from(txtreader_core::history::sidebar_width(
                            screen.sidebar_width,
                            width as f32 - 6.,
                        ));
                        self.ui
                            .view(id!(side))
                            .apply_over(cx, live! {width:(width)});
                        self.layout_frame = cx.new_next_frame();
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
                if !e.is_mouse {
                    self.run(cx, Command::ScrollPixels(e.scroll.y));
                } else if let Some(action) = Command::wheel_step(e.scroll.y) {
                    self.run(cx, action);
                }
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
