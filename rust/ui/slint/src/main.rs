#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use txtreader_core::{Action, Desktop, Screen, Tab, commands, tracking::TrackedText};

slint::slint! {
    import { Palette, LineEdit, ScrollView, Slider } from "std-widgets.slint";

    export struct Cursor { x:float, y:float }
    export struct Paragraph { content:string, start:int, top:float, heading:bool, bytes:int }
    export struct Tint { x:float, y:float, width:float, height:float }
    export enum Command {
        open, recent, sidebar, prev, next, mark, auto, slower, faster, fullscreen, theme,
        paper, dynamic, chapters, marks, matches, prev-group, next-group, delete-mark,
        clear-recent, page-up, page-down, up, down, tick, prev-hit, next-hit
    }
    export global Skin {
        in property <string> mode;
        in property <string> name;
        in property <color> window;
        in property <color> base;
        in property <color> text;
        in property <color> muted;
        in property <color> border;
        in property <color> hover;
        in property <color> accent;
        in property <color> accent-text;
        in property <color> sidebar;
        in property <color> frame;
        in property <float> frame-width;
        out property <bool> xp: mode == "xp";
        out property <bool> mac: mode == "macos";
        out property <brush> toolbar: xp ? @linear-gradient(180deg, #faf9f5, #e3dfcb) :
            mac ? @linear-gradient(180deg, #cdcdcd, #b4b4b4) : window;
    }
    component Button inherits Rectangle {
        in property <string> text;
        in property <bool> primary;
        in property <bool> enabled: true;
        callback clicked;
        accessible-role: button;
        accessible-label: text;
        accessible-enabled: enabled;
        forward-focus: focus;
        focus:=FocusScope {
            width:0;
            enabled:root.enabled;
            key-pressed(e)=>{
                if e.text==Key.Return || e.text==Key.Space {root.clicked();return accept;}
                return reject;
            }
        }
        accessible-action-default => { if root.enabled { root.clicked(); } }
        min-width: label.preferred-width + 12px;
        height: 30px;
        border-width: focus.has-focus ? 2px : 1px;
        border-radius: Skin.xp ? 3px : 5px;
        border-color: focus.has-focus ? Skin.accent : Skin.xp ? (hit.has-hover || primary ? #e5971e : #003c74)
            : hit.has-hover || primary ? Skin.accent : Skin.border;
        opacity: enabled ? 1 : 0.55;
        background: hit.pressed ? Skin.hover :
            Skin.xp ? (hit.has-hover ? @linear-gradient(180deg,#fff6dc,#f6f5f0,#fcd38a) :
                                        @linear-gradient(180deg,#fff,#ecebe5 85%,#d8d0c4)) :
            Skin.mac ? (primary ? @linear-gradient(180deg,#d3e6fa,#9cc5f2 50%,#7fb4ee 51%,#c3e2fc) :
                                    @linear-gradient(180deg,#fff,#f4f4f4 50%,#e9e9e9 51%,#fbfbfb)) :
            hit.has-hover ? Skin.hover : primary ? Skin.accent : Skin.base;
        label:=Text {
            text:root.text;
            color:root.primary && !Skin.mac && !Skin.xp && !hit.has-hover ? Skin.accent-text : Skin.text;
            horizontal-alignment:center;
            vertical-alignment:center;
        }
        hit:=TouchArea {
            enabled: root.enabled;
            mouse-cursor:pointer;
            clicked=>{root.clicked();}
        }
    }
    export component Reader inherits Window {
        in property <string> title-text;
        in property <image> app-icon;
        icon:app-icon;
        in property <string> content;
        in property <string> status;
        in property <string> search-label;
        in property <string> progress-label;
        in property <float> sidebar-width;
        in property <float> heading-space;
        in property <color> heading-ink;
        in property <[Paragraph]> paragraphs;
        in property <[string]> items;
        in property <string> empty-hint;
        in property <int> selected;
        in property <[string]> tools;
        in property <string> mark-label;
        in property <string> clear-label;
        in property <bool> show-clear;
        in property <bool> clear-pending;
        in property <Command> current-tab;
        in property <bool> prev-group;
        in property <bool> next-group;
        in property <bool> loaded;
        in property <bool> has-matches;
        in property <bool> scrolling;
        in property <color> match-bg;
        in property <color> match-fg;
        in property <color> match-tint;
        in property <[Tint]> tints;
        property <Cursor> caret;
        out property <float> text-width:body.width / 1px;
        out property <float> text-height:body.height / 1px;
        property <bool> settings;
        property <bool> searching;
        in property <bool> sidebar;
        in property <bool> fullscreen;
        in property <bool> ticking;
        in property <bool> dynamic;
        init => { Palette.color-scheme = Skin.mode == "dark" ? ColorScheme.dark : ColorScheme.light; }
        property <string> theme-id: Skin.mode;
        changed theme-id => { Palette.color-scheme = Skin.mode == "dark" ? ColorScheme.dark : ColorScheme.light; }
        in property <color> paper;
        in property <color> ink;
        in property <string> family;
        in property <float> size;
        in property <float> scroll-y;
        in property <float> spacing;
        in property <float> letter-spacing;
        in property <float> measure;
        in property <float> progress;
        in property <string> rule;
        in-out property <string> query;
        property <bool> editing-rule;
        property <bool> chrome: !fullscreen;

        public function cursor-at(offset:int)->Cursor {
            body.set-selection-offsets(offset,offset);
            return caret;
        }
        callback command(Command);
        callback tool(int);
        callback select-row(int);
        callback jump(float);
        callback key(string,bool,bool);
        callback resize-body(float,float);
        callback search(string);
        callback pattern(string);
        callback choose-family(string);
        callback inspect-row(float) -> string;
        callback offset-at(float,float)->int;
        in-out property <int> anchor;
        in-out property <int> head;
        in property <int> text-length;
        callback copy-text(int, int) -> string;
        callback mark-row();
        property <string> row-label;
        property <length> menu-x;
        property <length> menu-y;
        public function dismiss-menu() {context.close();}
        // Size controls after layout so their constraints do not feed back into window sizing.
        property <length> available-width: 1120px;
        changed width => { self.available-width = self.width; }
        preferred-width: 1120px;
        preferred-height: 760px;
        title: title-text;
        default-font-size: 15px;
        background: Skin.window;
        Rectangle {
            visible:root.chrome;
            border-width:Skin.frame-width * 1px;
            border-color:Skin.frame;
        }
        forward-focus: keys;
        changed fullscreen => {
            root.hide-query();
            keys.focus();
        }

        function apply-query(){
            if editing-rule {
                root.pattern(edit.text);
                editing-rule=false;
                searching=!fullscreen && root.query!="";
                edit.text=root.query;
            } else {
                root.query=edit.text;
                root.search(edit.text);
                searching=!fullscreen && edit.text!="";
            }
            keys.focus();
        }
        function show-marks(){
            root.command(Command.marks);
            marks-focus.focus();
        }
        function focus-query(is-rule:bool){
            searching=!is-rule;
            editing-rule=is-rule;
            edit.text=is-rule?root.rule:root.query;
            edit.focus();
            edit.select-all();
        }

        function hide-query() {
            if editing-rule {reset-query();} else {reset-query();searching=false;}
        }
        function close-query() {
            if !editing-rule {root.search("");}
            reset-query();
        }
        public function reset-query() {
            editing-rule=false;
            searching=!fullscreen && root.query!="";
            edit.text=root.query;
            keys.focus();
        }
        Timer {running:root.ticking;interval:root.scrolling ? 24ms : 100ms;triggered=>{root.command(Command.tick);}}
        keys:=FocusScope {
            key-pressed(e)=>{
                if e.repeat && (e.text==Key.F5 || e.text==Key.F11 || (e.modifiers.control && e.text=="p")) {return accept;}
                if root.loaded && e.modifiers.control && (e.text=="c" || e.text==Key.Insert) {
                    if root.anchor!=root.head {
                        clipboard.text=root.copy-text(root.anchor,root.head);
                        clipboard.select-all();
                        clipboard.copy();
                    }
                    return accept;
                }
                if root.loaded && e.modifiers.control && e.text=="a" {
                    root.anchor=0;
                    root.head=root.text-length;
                    return accept;
                }
                if e.text==Key.Tab || e.text==Key.Backtab {return reject;}
                if e.text==Key.Escape && !root.clear-pending && (root.searching || root.editing-rule) {root.hide-query();return accept;}
                if e.text=="/" {root.focus-query(false);return accept;}
                if e.text=="'" && !e.modifiers.control {root.show-marks();return accept;}
                if e.modifiers.control && e.text=="o" {root.command(Command.open);return accept;}
                if e.modifiers.control && e.text=="r" {root.focus-query(true);return accept;}
                root.key(e.text,e.modifiers.control,e.modifiers.shift);
                accept
            }
            marks-focus:=FocusScope {
                enabled:root.sidebar && root.current-tab==Command.marks;
                key-pressed(e)=>{
                    if e.text==Key.Delete && !e.modifiers.control && !e.modifiers.shift && root.selected>=0 {
                        root.command(Command.delete-mark);
                        return accept;
                    }
                    return reject;
                }
            }
            VerticalLayout{
                padding:root.chrome?8px:0px;
                spacing:6px;
                Rectangle{
                    visible: root.chrome || root.searching || root.editing-rule;
                    height:self.visible ? toolbar.preferred-height : 0px;
                    background:Skin.toolbar;
                    toolbar:=VerticalLayout{
                        padding:4px;
                        spacing:5px;
                        if root.chrome:HorizontalLayout{
                            spacing:4px;
                            Image{source:root.app-icon;width:28px;height:28px;image-fit:contain;}
                            Button{text:"打开";primary:true;clicked=>{root.command(Command.open);keys.focus();}}
                            if root.loaded:Button{text:"最近";primary:root.current-tab==Command.recent;clicked=>{root.command(Command.recent);keys.focus();}}
                            Button{text:"目录";enabled:root.loaded;clicked=>{root.command(Command.sidebar);keys.focus();}}
                            Button{text:"上章";enabled:root.loaded;clicked=>{root.command(Command.prev);keys.focus();}}
                            Button{text:"下章";enabled:root.loaded;clicked=>{root.command(Command.next);keys.focus();}}
                            Button{text:root.mark-label;enabled:root.loaded;clicked=>{root.command(Command.mark);keys.focus();}}
                            Rectangle{horizontal-stretch:1;}
                            Button{text:"搜索";enabled:root.loaded;primary:root.searching;clicked=>{root.focus-query(false);}}
                            Button{text:"排版";primary:root.settings;clicked=>{root.settings=!root.settings;keys.focus();}}
                            Button{text:root.scrolling?"暂停":"滚动";enabled:root.loaded;clicked=>{root.command(Command.auto);keys.focus();}}
                            Button{text:"全屏";clicked=>{root.command(Command.fullscreen);keys.focus();}}
                        }
                        Rectangle{
                            visible:root.searching || root.editing-rule;
                            height:self.visible ? 33px : 0px;
                            HorizontalLayout{
                                spacing:4px;
                                edit:=LineEdit{
                                    placeholder-text:root.editing-rule?"章节正则，留空恢复默认":"搜索全文   /";
                                    horizontal-stretch:1;
                                    edited(value)=>{if !root.editing-rule && value=="" {root.search("");}}
                                    accepted(value)=>{root.apply-query();}
                                    key-pressed(e)=>{
                                        if e.text==Key.Escape {root.hide-query();return accept;}
                                        if !root.editing-rule {
                                            if e.modifiers.control && e.text=="o" {root.command(Command.open);return accept;}
                                            if e.modifiers.control && e.text=="r" {root.focus-query(true);return accept;}
                                            if e.text==Key.F5 || e.text==Key.F11 || (e.modifiers.control && e.text=="p") {
                                                if !e.repeat {root.key(e.text,e.modifiers.control,e.modifiers.shift);}
                                                return accept;
                                            }
                                        }
                                        reject
                                    }
                                }
                                Button{text:root.editing-rule?"应用":"查找";clicked=>{root.apply-query();}}
                                if !root.editing-rule:Button{text:"上一个";enabled:root.has-matches;clicked=>{root.command(Command.prev-hit);keys.focus();}}
                                if !root.editing-rule:Button{text:"下一个";enabled:root.has-matches;clicked=>{root.command(Command.next-hit);keys.focus();}}
                                Button{text:root.editing-rule?"取消":"关闭查找";clicked=>{root.close-query();}}
                            }
                        }
                        if root.chrome && root.settings:HorizontalLayout{
                            spacing:4px;
                            for name[i] in root.tools:Button{text:name;clicked=>{root.tool(i);keys.focus();}}
                        }
                        if root.chrome && root.settings:HorizontalLayout{
                            spacing:4px;
                            family-edit:=LineEdit{text:root.family;placeholder-text:"默认字体";accepted=>{root.choose-family(self.text);keys.focus();}}
                            Button{text:"应用字体";clicked=>{root.choose-family(family-edit.text);keys.focus();}}
                            Button{text:"主题 · "+Skin.name;primary:true;clicked=>{root.command(Command.theme);keys.focus();}}
                            Button{text:"纸色";enabled:!root.dynamic;clicked=>{root.command(Command.paper);keys.focus();}}
                            Button{text:root.dynamic?"关闭动态背景":"开启动态背景";clicked=>{root.command(Command.dynamic);keys.focus();}}
                            Button{text:"章节规则";clicked=>{root.focus-query(true);}}
                        }
                    }
                }
                HorizontalLayout{
                    spacing:6px;
                    if !root.loaded:Rectangle{horizontal-stretch:1;}
                    if !root.loaded || root.sidebar:VerticalLayout{
                        width:root.loaded ? min(root.sidebar-width * 1px, root.available-width / 2) : 440px;
                        spacing:root.loaded ? 5px : 12px;
                        if !root.loaded:Rectangle{vertical-stretch:1;}
                        if !root.loaded:VerticalLayout {
                            spacing:12px;
                            Text{text:"开始阅读";font-size:32px;font-weight:700;color:Skin.text;}
                            Text{text:"选择一本 txt 小说开始阅读。";color:Skin.muted;wrap:word-wrap;}
                            HorizontalLayout{
                                Button{text:"打开文件";primary:true;clicked=>{root.command(Command.open);keys.focus();}}
                                Rectangle{horizontal-stretch:1;}
                            }
                            if root.sidebar:Text{text:"最近阅读";font-weight:600;color:Skin.text;}
                        }
                        if root.loaded:HorizontalLayout{
                            Button{text:"目录";primary:root.current-tab==Command.chapters;clicked=>{root.command(Command.chapters);keys.focus();}}
                            Button{text:"书签";primary:root.current-tab==Command.marks;clicked=>{root.show-marks();}}
                            Button{text:"搜索";primary:root.current-tab==Command.matches;clicked=>{root.command(Command.matches);keys.focus();}}
                        }
                        if root.sidebar:Rectangle {
                            background: root.loaded ? Skin.sidebar : Skin.base;
                            vertical-stretch:4;
                            ScrollView{
                                content-width: self.visible-width;
                                VerticalLayout{
                                    spacing:2px;
                                    if root.empty-hint!="":Text{text:root.empty-hint;wrap:word-wrap;color:Skin.text;}
                                    for item[i] in root.items:Rectangle{
                                        height:max(34px,item-label.preferred-height + 10px);
                                        accessible-role:button;
                                        accessible-label:item;
                                        accessible-action-default=>{root.select-row(i);keys.focus();}
                                        background:i==root.selected ? (Skin.mac ? @linear-gradient(180deg,#4a83cb,#2459a8) : Skin.accent) : touch.has-hover?Skin.hover:transparent;
                                        item-label:=Text{text:item;x:6px;width:parent.width - 12px;horizontal-alignment:left;wrap:word-wrap;color:i==root.selected ? Skin.accent-text : Skin.xp ? #1c4ba0 : Skin.text;}
                                        touch:=TouchArea{clicked=>{root.select-row(i);if root.current-tab==Command.marks {marks-focus.focus();} else {keys.focus();}}}
                                    }
                                    Rectangle{vertical-stretch:1;}
                                }
                            }
                        }
                        if root.prev-group || root.next-group:HorizontalLayout{
                            Button{enabled:root.prev-group;text:"上一组";clicked=>{root.command(Command.prev-group);keys.focus();}}
                            Button{enabled:root.next-group;text:"下一组";clicked=>{root.command(Command.next-group);keys.focus();}}
                        }
                        if root.current-tab==Command.marks:Button{enabled:root.selected>=0;text:"删除书签";clicked=>{root.command(Command.delete-mark);keys.focus();}}
                        if root.show-clear:Button{text:root.clear-label;clicked=>{root.command(Command.clear-recent);keys.focus();}}
                        if !root.loaded:Rectangle{vertical-stretch:1;}
                    }
                    page:=Rectangle{
                        background:root.loaded ? root.paper : Skin.window;
                        horizontal-stretch:1;
                        vertical-stretch:1;
                        clip:true;
                        property <length> measure: self.width - min(80px, root.size * 1.6px);
                        changed measure=>{root.resize-body(self.measure/1px,self.height/1px);}
                        changed height=>{root.resize-body(self.measure/1px,self.height/1px);}
                        context:=PopupWindow {
                            x:root.menu-x;
                            y:root.menu-y;
                            width:142px;
                            height:84px;
                            close-policy: close-on-click-outside;
                            VerticalLayout {
                                padding:6px;
                                spacing:4px;
                                Button{text:root.row-label==""?"添加书签":root.row-label;enabled:root.row-label!="";clicked=>{context.close();root.mark-row();keys.focus();}}
                                Button{text:"书签列表";clicked=>{context.close();root.show-marks();}}
                            }
                        }
                        for tint in root.tints:Rectangle{
                            x:body.x + tint.x * 1px;
                            y:body.y + tint.y * 1px;
                            width:tint.width * 1px;
                            height:tint.height * 1px;
                            background:root.match-tint;
                        }
                        clipboard:=TextInput{visible:false;single-line:false;read-only:true;}
                        body:=TextInput{
                            visible:false;
                            cursor-position-changed(pos)=>{root.caret={x:pos.x / 1px,y:pos.y / 1px};}
                            single-line:false;
                            width:min(page.measure,root.measure * 1px);
                            x:(page.width - self.width)/2;
                            y:(root.heading-space - root.scroll-y) * 1px;
                            height:max(1px, page.height - root.heading-space * 1px);
                            read-only:true;
                            text:root.content;
                            font-size:root.size * 1px;
                            font-family:root.family;
                            line-height-factor:root.spacing * 0.86;
                            letter-spacing:root.letter-spacing * 1px;
                            wrap:word-wrap;
                            vertical-alignment:top;
                        }
                        for block in root.paragraphs:TextInput{
                            property <int> a: clamp(root.anchor - block.start,0,block.bytes);
                            property <int> b: clamp(root.head - block.start,0,block.bytes);
                            init=>{self.set-selection-offsets(self.a,self.b);}
                            changed a=>{self.set-selection-offsets(self.a,self.b);}
                            changed b=>{self.set-selection-offsets(self.a,self.b);}
                            changed text=>{self.set-selection-offsets(self.a,self.b);}
                            single-line:false;
                            read-only:true;
                            selection-background-color:root.match-bg;
                            selection-foreground-color:root.match-fg;
                            width:body.width;
                            x:body.x;
                            y:body.y + block.top * 1px;
                            height:self.preferred-height;
                            text:block.content;
                            color:block.heading ? root.heading-ink : root.ink;
                            font-size:body.font-size;
                            font-family:body.font-family;
                            line-height-factor:body.line-height-factor;
                            letter-spacing:body.letter-spacing;
                            wrap:word-wrap;
                            vertical-alignment:top;
                        }
                        TouchArea{
                            enabled:root.loaded;
                            mouse-cursor:text;
                            function offset()->int {
                                return root.offset-at((self.mouse-x - body.x)/1px,(self.mouse-y - body.y)/1px);
                            }
                            moved=>{root.head=self.offset();}
                            scroll-event(e)=>{root.command(e.delta-y<0?Command.down:Command.up);accept}
                            pointer-event(e)=>{
                                if e.button==PointerEventButton.left && e.kind==PointerEventKind.down {
                                    keys.focus();
                                    root.anchor=self.offset();
                                    root.head=root.anchor;
                                }
                                if e.button==PointerEventButton.right && e.kind==PointerEventKind.down {
                                    root.menu-x=self.mouse-x;
                                    root.menu-y=self.mouse-y;
                                    root.row-label=root.inspect-row((self.mouse-y - body.y)/1px);
                                    context.show();
                                }
                            }
                        }
                    }
                }
                if root.chrome:HorizontalLayout{
                    spacing:6px;
                    Text{text:root.status;color:Skin.text;overflow:elide;horizontal-stretch:1;}
                    if root.loaded:Button{text:"上页";clicked=>{root.command(Command.page-up);keys.focus();}}
                    if root.scrolling:Button{text:"减速";clicked=>{root.command(Command.slower);keys.focus();}}
                    if root.scrolling:Button{text:"加速";clicked=>{root.command(Command.faster);keys.focus();}}
                    if root.loaded:Slider{maximum:1;width:min(180px, root.available-width / 4);value:root.progress;changed(value)=>{root.jump(value);}}
                    if root.loaded:Button{text:"下页";clicked=>{root.command(Command.page-down);keys.focus();}}
                    Text{text:root.search-label;color:Skin.text;}
                    Text{text:root.progress-label;color:Skin.text;}
                }
            }
        }
    }
}

fn command(command: Command) -> Option<Action> {
    Some(match command {
        Command::Theme => Action::Theme,
        Command::Open => Action::Open(rfd::FileDialog::new().pick_file()?),
        Command::PrevHit => Action::NextMatch(true),
        Command::NextHit => Action::NextMatch(false),
        Command::Recent => Action::Tab(Tab::Recent),
        Command::Chapters => Action::Tab(Tab::Chapters),
        Command::Matches => Action::Tab(Tab::Matches),
        Command::Marks => Action::Tab(Tab::Marks),
        Command::Sidebar => Action::ToggleSidebar,
        Command::Mark => Action::ToggleMark,
        Command::Prev => Action::Chapter(-1),
        Command::Next => Action::Chapter(1),
        Command::Fullscreen => Action::Fullscreen,
        Command::PageUp => Action::Page(-1),
        Command::PageDown => Action::Page(1),
        Command::PrevGroup => Action::ListPage(-1),
        Command::NextGroup => Action::ListPage(1),
        Command::DeleteMark => Action::DeleteMark,
        Command::ClearRecent => Action::ClearRecent,
        Command::Up => Action::Lines(-3),
        Command::Down => Action::Lines(3),
        Command::Tick => Action::Tick,
        Command::Paper => Action::Background,
        Command::Dynamic => Action::Dynamic,
        Command::Auto => Action::Auto,
        Command::Slower => Action::Speed(-1),
        Command::Faster => Action::Speed(1),
    })
}

fn strings(values: impl Iterator<Item = SharedString>) -> ModelRc<SharedString> {
    Rc::new(VecModel::from(values.collect::<Vec<_>>())).into()
}

#[derive(Default)]
struct Revisions {
    #[cfg(all(feature = "tray", target_os = "linux"))]
    tray: Option<Rc<txtreader_core::tray::Indicator>>,
    book: Cell<Option<u64>>,
    body: Cell<Option<u64>>,
    items: Cell<Option<u64>>,
    layout: RefCell<TextMap>,
}

// TextInput exposes one selection. Use its own shaped cursor coordinates for
// the other matches so that CJK wrapping, fonts and tracking stay in sync.
fn tint_matches(
    ui: &Reader,
    highlights: &[std::ops::Range<usize>],
    active: Option<usize>,
    line: f32,
    caret: impl Fn(usize) -> Cursor,
) {
    let mut tints = Vec::new();
    let mut ranges = highlights
        .iter()
        .filter(|r| Some(r.start) != active)
        .peekable();
    while let Some(hit) = ranges.next() {
        let mut end = hit.end;
        while let Some(next) = ranges.next_if(|r| r.start == end) {
            end = next.end;
        }
        let start = caret(hit.start);
        let stop = caret(end);
        if start.y == stop.y {
            tints.push(Tint {
                x: start.x.min(stop.x),
                y: start.y,
                width: (stop.x - start.x).abs(),
                height: line,
            });
        } else {
            let width = ui.get_text_width();
            tints.push(Tint {
                x: start.x,
                y: start.y,
                width: (width - start.x).max(0.),
                height: line,
            });
            if stop.y - start.y > line + 1. {
                tints.push(Tint {
                    x: 0.,
                    y: start.y + line,
                    width,
                    height: stop.y - start.y - line,
                });
            }
            tints.push(Tint {
                x: 0.,
                y: stop.y,
                width: stop.x,
                height: line,
            });
        }
    }
    ui.set_tints(Rc::new(VecModel::from(tints)).into());
}

fn render(ui: &Reader, model: &RefCell<Desktop>, revisions: &Revisions) {
    let s = model.borrow().screen();
    let switched = revisions
        .book
        .replace(Some(s.book_revision))
        .is_some_and(|book| book != s.book_revision);
    ui.set_title_text(format!("{} · Slint", s.title).into());
    ui.set_mark_label(s.mark_label().into());
    ui.set_show_clear(s.enabled(&Action::ClearRecent));
    ui.set_clear_label(s.clear_label().into());
    ui.set_current_tab(match s.tab {
        Tab::Recent => Command::Recent,
        Tab::Chapters => Command::Chapters,
        Tab::Marks => Command::Marks,
        Tab::Matches => Command::Matches,
    });
    ui.set_prev_group(s.can_prev_group);
    ui.set_next_group(s.can_next_group);
    ui.set_loaded(s.loaded);
    ui.set_has_matches(s.has_matches);
    ui.set_scrolling(s.scrolling);
    ui.set_match_bg(Color::from_argb_encoded(0xff000000 | s.match_bg));
    ui.set_match_fg(Color::from_argb_encoded(0xff000000 | s.match_fg));
    ui.set_family(s.font_family.as_str().into());
    ui.set_size(s.font_size);
    ui.set_spacing(s.line_height() / s.font_size);
    ui.set_sidebar_width(s.sidebar_width);
    ui.set_heading_space(s.heading_space());
    ui.set_heading_ink(Color::from_argb_encoded(0xff000000 | s.heading_ink));
    ui.set_scroll_y(s.scroll_y);
    ui.set_letter_spacing(s.letter_spacing);
    ui.set_measure(s.width);
    ui.set_match_tint(Color::from_argb_encoded(0xff000000 | s.match_tint));
    if revisions.body.replace(Some(s.body_revision)) != Some(s.body_revision) {
        ui.invoke_dismiss_menu();
        let tracked = TrackedText::for_page(&s, 0.);
        let highlights: Vec<_> = s
            .highlights
            .iter()
            .map(|r| tracked.display(r.clone()))
            .collect();
        let active = s.active_hit.map(|i| tracked.display(i..i).start);
        ui.set_content(tracked.text.as_str().into());
        let layout = TextMap::new(&tracked.text, s.paragraph_gap());
        let caret = |at| layout.cursor(ui, at);
        if s.loaded && !s.body.is_empty() && ui.get_text_height() > 0. {
            let limit = (ui.get_text_height() - s.line_height()).max(0.);
            let offsets = &layout.offsets;
            let first_hidden = offsets.partition_point(|&i| caret(i).y <= limit);
            let end = offsets
                .get(first_hidden)
                .copied()
                .unwrap_or(tracked.text.len());
            s.report_visible(tracked.source(end..end).start);
        }
        if !s.highlights.is_empty() || ui.get_tints().row_count() > 0 {
            tint_matches(ui, &highlights, active, s.line_height(), caret);
        }
        let hit = highlights
            .iter()
            .find(|r| Some(r.start) == active)
            .cloned()
            .unwrap_or_default();
        ui.set_anchor(hit.start as i32);
        ui.set_head(hit.end as i32);
        ui.set_text_length(tracked.text.len() as i32);
        let mut paragraphs = Vec::new();
        if s.loaded {
            for (&start, content) in layout.starts.iter().zip(tracked.text.split('\n')) {
                let top = caret(start).y;
                if top > ui.get_text_height() + s.line_height() {
                    break;
                }
                let offset = tracked.source(start..start).start;
                paragraphs.push(Paragraph {
                    content: content.into(),
                    top,
                    start: start as i32,
                    heading: s.headings.binary_search(&offset).is_ok(),
                    bytes: content.len() as i32,
                });
            }
        }
        revisions.layout.replace(layout);
        ui.set_paragraphs(Rc::new(VecModel::from(paragraphs)).into());
    }
    ui.set_status(s.chapter_label.into());
    ui.set_search_label(s.search_label.into());
    ui.set_progress_label(s.progress_label.into());
    if revisions.items.replace(Some(s.items_revision)) != Some(s.items_revision) {
        ui.set_empty_hint(s.empty_hint.into());
        ui.set_items(strings(s.items.iter().map(|v| v.as_str().into())));
    }
    ui.set_selected(s.selected.map_or(-1, |v| v as i32));
    ui.set_sidebar(s.sidebar);
    ui.set_clear_pending(s.clear_pending);
    ui.set_fullscreen(s.fullscreen);
    if ui.window().is_fullscreen() != s.fullscreen {
        ui.window().set_fullscreen(s.fullscreen);
    }
    ui.set_ticking(s.scrolling || s.dynamic || model.borrow().busy());
    ui.set_dynamic(s.dynamic);
    let skin = ui.global::<Skin>();
    if skin.get_mode().as_str() != s.theme.id() {
        #[cfg(all(feature = "tray", target_os = "linux"))]
        if let Some(tray) = &revisions.tray {
            tray.set_theme(s.theme);
        }
        let p = s.theme.palette();
        let image = slint::Image::from_rgba8(
            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                s.theme.app_icon(),
                32,
                32,
            ),
        );
        ui.set_app_icon(image);
        let rgb = |value| Color::from_argb_encoded(0xff000000 | value);
        skin.set_mode(s.theme.id().into());
        skin.set_name(s.theme.name().into());
        skin.set_window(rgb(p.window));
        skin.set_text(rgb(p.text));
        skin.set_base(rgb(p.base));
        skin.set_muted(rgb(p.muted));
        skin.set_border(rgb(p.border));
        skin.set_hover(rgb(p.hover));
        skin.set_accent(rgb(p.accent));
        skin.set_accent_text(rgb(p.accent_text));
        skin.set_frame(rgb(p.frame));
        skin.set_frame_width(p.frame_width as f32);
        skin.set_sidebar(rgb(p.sidebar));
    }
    ui.set_paper(Color::from_argb_encoded(0xff000000 | s.paper));
    ui.set_ink(Color::from_argb_encoded(0xff000000 | s.ink));
    ui.set_progress(s.progress);
    ui.set_rule(s.rule.into());
    ui.set_query(s.query.into());
    if switched {
        ui.invoke_reset_query();
    }
}

#[derive(Default)]
struct TextMap {
    starts: Vec<usize>,
    offsets: Vec<usize>,
    gap: f32,
}

impl TextMap {
    fn new(text: &str, gap: f32) -> Self {
        Self {
            starts: std::iter::once(0)
                .chain(text.match_indices('\n').map(|(i, _)| i + 1))
                .collect(),
            offsets: text
                .char_indices()
                .map(|(i, _)| i)
                .chain([text.len()])
                .collect(),
            gap,
        }
    }

    fn cursor(&self, ui: &Reader, at: usize) -> Cursor {
        let mut cursor = ui.invoke_cursor_at(at as i32);
        let paragraph = self
            .starts
            .partition_point(|&start| start <= at)
            .saturating_sub(1);
        cursor.y += paragraph as f32 * self.gap;
        cursor
    }

    fn row(&self, ui: &Reader, y: f32) -> &[usize] {
        let top = |i| self.cursor(ui, i).y;
        let upper = self.offsets.partition_point(|&i| top(i) <= y);
        if upper == 0 {
            return &[];
        }
        let start = top(self.offsets[upper - 1]);
        let first = self.offsets[..upper].partition_point(|&i| top(i) < start);
        &self.offsets[first..upper]
    }

    fn offset_at(&self, ui: &Reader, x: f32, y: f32) -> usize {
        let row = self.row(ui, y);
        let pos = |i| self.cursor(ui, i).x;
        let right = row.partition_point(|&i| pos(i) < x);
        match (
            right.checked_sub(1).and_then(|i| row.get(i)),
            row.get(right),
        ) {
            (Some(&a), Some(&b)) if x < (pos(a) + pos(b)) * 0.5 => a,
            (_, Some(&b)) => b,
            (Some(&a), None) => a,
            _ => 0,
        }
    }

    fn clicked_line(&self, ui: &Reader, s: &Screen, y: f32) -> Option<std::ops::Range<usize>> {
        let row = self.row(ui, y);
        let start = *row.first()?;
        if y >= self.cursor(ui, start).y + s.line_height() {
            return None;
        }
        let last = *row.last()?;
        let tracked = TrackedText::for_page(s, 0.);
        let end = tracked.text.ceil_char_boundary(last.saturating_add(1));
        let line = tracked.source(start..end);
        let text = s.body.get(line.clone())?.trim_end_matches(['\r', '\n']);
        (!text.is_empty() && !text.contains('\n')).then_some(line.start..line.start + text.len())
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = Reader::new()?;
    let state = Rc::new(RefCell::new(Desktop::new()));
    let tools = commands::APPEARANCE
        .into_iter()
        .filter(|c| {
            matches!(
                c.action,
                Action::Font(_) | Action::LetterSpacing(_) | Action::Spacing(_) | Action::Width(_)
            )
        })
        .collect::<Vec<_>>();
    ui.set_tools(strings(tools.iter().map(|p| p.label.into())));
    #[cfg(all(feature = "tray", target_os = "linux"))]
    let tray = {
        use txtreader_core::tray::{Event, Indicator};
        let weak = ui.as_weak();
        let tray = Indicator::connect_winit(state.borrow().screen().theme, move |event| {
            let _ = weak.upgrade_in_event_loop(move |ui| match event {
                Event::Quit => {
                    let _ = slint::quit_event_loop();
                }
                Event::Toggle if ui.window().is_visible() => {
                    let _ = ui.hide();
                }
                _ if !ui.window().is_visible() => {
                    let _ = ui.show();
                }
                _ => {}
            });
        })
        .map(Rc::new);
        if let Some(indicator) = tray.clone() {
            let model = state.clone();
            ui.window().on_close_requested(move || {
                model.borrow_mut().flush();
                if !indicator.available() {
                    let _ = slint::quit_event_loop();
                }
                slint::CloseRequestResponse::HideWindow
            });
        }
        tray
    };
    let revisions = Rc::new(Revisions {
        #[cfg(all(feature = "tray", target_os = "linux"))]
        tray: tray.clone(),
        ..Default::default()
    });
    render(&ui, &state, &revisions);
    let cache = revisions.clone();
    let weak = ui.as_weak();
    let model = state.clone();
    let dispatch = move |a| {
        let mut desktop = model.borrow_mut();
        let opening = matches!(a, Action::Open(_))
            || matches!(a, Action::Item(_)) && desktop.tab() == Tab::Recent;
        desktop.dispatch(a);
        drop(desktop);
        let ui = weak.unwrap();
        render(&ui, &model, &cache);
        if opening {
            ui.invoke_reset_query();
        }
    };
    use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};
    let send = dispatch.clone();
    ui.window().on_winit_window_event(move |_, event| {
        if let WindowEvent::DroppedFile(path) = event {
            send(Action::DropFile(path.clone()));
            return EventResult::PreventDefault;
        }
        EventResult::Propagate
    });
    let send = dispatch.clone();
    ui.on_select_row(move |i| send(Action::Item(i as usize)));
    let target = Rc::new(RefCell::new(None));
    let selected = target.clone();
    let weak = ui.as_weak();
    let model = state.clone();
    ui.on_copy_text(move |a, b| {
        let s = model.borrow().screen();
        let tracked = TrackedText::for_page(&s, 0.);
        let range = tracked.source(a.min(b).max(0) as usize..a.max(b).max(0) as usize);
        s.body.get(range).unwrap_or_default().into()
    });
    let cache = revisions.clone();
    let reader = ui.as_weak();
    ui.on_offset_at(move |x, y| cache.layout.borrow().offset_at(&reader.unwrap(), x, y) as i32);
    let cache = revisions.clone();
    let model = state.clone();
    ui.on_inspect_row(move |y| {
        let ui = weak.unwrap();
        let screen = model.borrow().screen();
        let line = cache.layout.borrow().clicked_line(&ui, &screen, y);
        let Some(line) = line else {
            selected.take();
            return SharedString::default();
        };
        let marked =
            txtreader_core::history::bookmark_slot(&screen.bookmarks, line.clone()).is_ok();
        selected.replace(Some(Action::ToggleMarkAt {
            line,
            revision: screen.body_revision,
        }));
        commands::mark_label(marked).into()
    });
    let send = dispatch.clone();
    ui.on_mark_row(move || {
        if let Some(action) = target.take() {
            send(action);
        }
    });
    let send = dispatch.clone();
    ui.on_jump(move |f| send(Action::Jump(f)));
    let send = dispatch.clone();
    ui.on_search(move |s| send(Action::Search(s.to_string())));
    let send = dispatch.clone();
    ui.on_pattern(move |s| send(Action::Rule(s.to_string())));
    let send = dispatch.clone();
    ui.on_choose_family(move |s| send(Action::FontFamily(s.trim().to_owned())));
    let send = dispatch.clone();
    ui.on_resize_body(move |w, h| {
        if w > 80. && h > 100. {
            send(Action::Resize {
                width: w,
                height: h - 28.,
            });
        }
    });
    let send = dispatch.clone();
    ui.on_tool(move |i| send(tools[i as usize].action.clone()));
    ui.on_command(move |name| {
        if let Some(a) = command(name) {
            dispatch(a);
        }
    });
    let weak = ui.as_weak();
    ui.on_key(move |k, ctrl, shift| {
        use slint::platform::Key;
        let mut desktop = state.borrow_mut();
        let mut key = k.to_lowercase();
        for name in [
            Key::F5,
            Key::F11,
            Key::Escape,
            Key::PageUp,
            Key::PageDown,
            Key::Home,
            Key::End,
            Key::Delete,
            Key::UpArrow,
            Key::DownArrow,
        ] {
            if k.starts_with(char::from(name)) {
                key = match name {
                    Key::UpArrow => "up".to_owned(),
                    Key::DownArrow => "down".to_owned(),
                    _ => format!("{name:?}").to_lowercase(),
                };
                break;
            }
        }
        if desktop.key(&key, ctrl, shift) {
            drop(desktop);
            render(&weak.unwrap(), &state, &revisions);
        }
    });
    #[cfg(all(feature = "tray", target_os = "linux"))]
    if tray.is_some() {
        ui.show()?;
        return slint::run_event_loop_until_quit();
    }
    ui.run()
}
