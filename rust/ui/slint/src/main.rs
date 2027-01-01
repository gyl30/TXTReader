#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use txtreader_core::{
    Action, Desktop, Screen, Tab, commands,
    toolbar::{self, Tool},
    tracking::TrackedText,
};

slint::slint! {
    import { Palette, LineEdit, ListView } from "std-widgets.slint";

    export struct Cursor { x:float, y:float }
    export struct Paragraph { content:string, start:int, top:float, heading:bool, bytes:int }
    export struct Tint { x:float, y:float, width:float, height:float }
    export enum WindowAction { close, minimize, maximize }
    export struct WindowButton { action: WindowAction, x: float, glyph: string, light:color }
    export struct RecentEntry { name:string, path:string }
    export struct ToolItem {
        index:int, label:string, hint:string, icon:image, enabled:bool,
        active:bool, separator:bool, cell:float, font-picker:bool, recent:bool
    }
    export enum Command {
        open, recent, chapters, marks, matches, prev-group, next-group, delete-mark,
        clear-recent, up, down, tick
    }
    export global Skin {
        in property <string> mode;
        in property <bool> dark;
        in property <string> name;
        in property <color> window;
        in property <color> title;
        in property <color> title-text;
        in property <color> base;
        in property <color> text;
        in property <color> muted;
        in property <color> border;
        in property <color> hover;
        in property <color> accent;
        in property <color> accent-text;
        in property <color> sidebar;
        in property <color> selected;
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
        min-width: label.preferred-width + 6px;
        horizontal-stretch:0;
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
    component ToolbarButton inherits Rectangle {
        in property <ToolItem> tool;
        in property <bool> compact;
        callback clicked;
        callback hover(bool, length);
        width:(compact ? 28px : tool.cell*1px) + (tool.separator ? 8px : 0px);
        height:30px;
        accessible-role:button;
        accessible-label:tool.label;
        accessible-enabled:tool.enabled;
        accessible-action-default=>{if tool.enabled {root.clicked();}}
        forward-focus:focus;
        focus:=FocusScope {
            enabled:root.tool.enabled;
            key-pressed(e)=>{
                if e.text==Key.Return || e.text==Key.Space {root.clicked();return accept;}
                return reject;
            }
        }
        if tool.separator: Rectangle {x:3px;width:1px;height:17px;background:Skin.border;}
        Rectangle {
            x:root.tool.separator ? 8px : 0px;
            width:parent.width - self.x;
            border-radius:3px;
            border-width:focus.has-focus ? 1px : 0;
            border-color:Skin.accent;
            background:root.tool.enabled && hit.has-hover ? Skin.hover :
                root.tool.active ? Skin.accent.with-alpha(0.12) : transparent;
            opacity:root.tool.enabled ? 1 : 0.45;
            if root.compact:Image{width:18px;height:18px;source:root.tool.icon;}
            if !root.compact:Text{
                text:root.tool.label;
                color:Skin.text;
                font-size:13px;
                horizontal-alignment:center;
                vertical-alignment:center;
            }
            hit:=TouchArea {
                mouse-cursor:root.tool.enabled ? pointer : default;
                changed has-hover=>{root.hover(self.has-hover,self.absolute-position.x);}
                clicked=>{if root.tool.enabled {root.clicked();}}
            }
        }
    }
    export component Reader inherits Window {
        no-frame:true;
        resize-border-width:root.chrome ? 4px : 0px;
        in property <[WindowButton]> window-buttons;
        in property <float> button-width;
        in property <float> button-height;
        in property <float> title-height;
        property <length> bar-height: root.chrome ? root.title-height * 1px : 0px;
        callback window-action(WindowAction);
        in property <string> title-text;
        in property <image> app-icon;
        icon:app-icon;
        in property <string> content;
        in property <string> status;
        in property <string> search-label;
        in property <bool> search-feedback;
        in property <float> search-width;
        in property <string> progress-label;
        in property <float> sidebar-width;
        in property <color> heading-ink;
        in property <[Paragraph]> paragraphs;
        in property <[string]> items;
        in property <[string]> item-hints;
        in property <string> empty-hint;
        in property <int> selected;
        in property <[ToolItem]> tools;
        in property <[ToolItem]> navigation;
        in property <float> row-width;
        in property <bool> show-tabs;
        property <bool> compact:available-width < row-width * 1px;
        property <string> tooltip;
        property <length> tip-x;
        function hint(show:bool, value:string, pos:length) {
            if show {root.tooltip=value;root.tip-x=pos;}
            else if root.tooltip==value {root.tooltip="";}
        }
        in property <string> clear-label;
        in property <bool> show-clear;
        in property <bool> clear-pending;
        in property <Command> current-tab;
        in property <bool> prev-group;
        in property <bool> next-group;
        in property <bool> loaded;
        in property <bool> scrolling;
        in property <color> match-bg;
        in property <color> match-fg;
        in property <color> match-tint;
        in property <[Tint]> tints;
        property <Cursor> caret;
        out property <float> text-width:body.width / 1px;
        out property <float> text-height:body.height / 1px;
        property <bool> searching;
        in property <bool> sidebar;
        in property <bool> fullscreen;
        in property <bool> ticking;
        in property <bool> dynamic;
        in property <bool> tray-hidden;
        in property <bool> wm-minimized;
        property <bool> suspended: self.minimized || self.wm-minimized || self.tray-hidden;
        callback suspend(bool);
        changed suspended => { root.suspend(root.suspended); }
        in property <int> scroll-interval;
        property <length> physical-pixel: 1phx;
        init => { Palette.color-scheme = Skin.dark ? ColorScheme.dark : ColorScheme.light; }
        property <bool> theme-dark: Skin.dark;
        changed theme-dark => { Palette.color-scheme = Skin.dark ? ColorScheme.dark : ColorScheme.light; }
        in property <color> paper;
        in property <color> ink;
        in property <string> family;
        in property <float> size;
        in property <float> scroll-y;
        in property <float> spacing;
        in property <float> letter-spacing;
        in property <float> measure;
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
        callback resize-sidebar(float);
        callback recent-entries() -> [RecentEntry];
        callback open-recent(int);
        callback clear-list();
        property <[RecentEntry]> files;
        property <length> recent-x;
        callback select-row(int);
        callback delete-row(int);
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
        property <length> available-width: 1024px;
        changed width => { self.available-width = self.width; }
        preferred-width:1024px;
        min-width:720px;
        preferred-height:768px;
        min-height:430px;
        title: title-text;
        default-font-size: 14px;
        background: Skin.window;
        Rectangle {
            visible:root.chrome;
            border-width:Skin.frame-width * 1px;
            border-color:Skin.frame;
        }
        forward-focus: keys;
        public function hide-recent() {recent-menu.close();}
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
        public function reset-query() {
            editing-rule=false;
            searching=!fullscreen && root.query!="";
            edit.text=root.query;
            keys.focus();
        }
        Timer {
            running:root.ticking || (!root.suspended && (root.scrolling || root.dynamic));
            interval: !root.suspended && root.scrolling
                ? clamp(root.scroll-interval * (root.physical-pixel / 1px) * 1ms, 24ms, root.ticking ? 100ms : 1000ms)
                : root.ticking ? 100ms : 1200ms;
            triggered=>{root.command(Command.tick);}
        }
        keys:=FocusScope {
            key-pressed(e)=>{
                if e.repeat && (e.text==Key.F5 || e.text==Key.F11 || (e.modifiers.control && (e.text=="p" || e.text=="t"))) {return accept;}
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
                if root.loaded && e.text=="/" {root.focus-query(false);return accept;}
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
                if root.chrome:Rectangle {
                    height:root.bar-height;
                    background:Skin.xp ? @linear-gradient(180deg,#3c8cf6,#2d74ea 8%,#1462dd 18%,#0a5ad8 55%,#0853cf 88%,#0640ae) :
                        Skin.mac ? @linear-gradient(180deg,#ededed,#dedede 5%,#cdcdcd) : Skin.title;
                    WindowMoveArea {
                        Text {
                            x:Skin.mac ? 80px : 12px;
                            width:parent.width - 160px;
                            vertical-alignment:center;
                            horizontal-alignment:Skin.mac ? center : left;
                            text:root.title-text;
                            color:Skin.title-text;
                            overflow:elide;
                        }
                        TouchArea {double-clicked=>{root.window-action(WindowAction.maximize);}}
                        for btn in root.window-buttons:Rectangle {
                            x:Skin.mac ? btn.x * 1px : parent.width + btn.x * 1px;
                            width:root.button-width * 1px;
                            height:root.button-height * 1px;
                            y:(parent.height - self.height)/2;
                            accessible-role:button;
                            accessible-label:btn.action==WindowAction.close?"关闭":btn.action==WindowAction.maximize?"最大化或还原":"最小化";
                            accessible-action-default=>{root.window-action(btn.action);}
                            Rectangle {
                                width:Skin.mac ? 14px : parent.width;
                                height:Skin.mac ? 14px : parent.height;
                                border-radius:Skin.mac ? 7px : Skin.xp ? 3px : 0px;
                                border-width:Skin.mac || Skin.xp ? 1px : 0px;
                                border-color:Skin.xp ? white : Skin.border;
                                background:Skin.mac ? btn.light : Skin.xp ?
                                    (btn.action==WindowAction.close ? #d9572f : #3a72e6) :
                                    hover.has-hover ? (btn.action==WindowAction.close ? #d43c31 : Skin.hover) : transparent;
                                Text {
                                    horizontal-alignment:center;
                                    vertical-alignment:center;
                                    color:hover.has-hover && btn.action==WindowAction.close && !Skin.mac ? white : Skin.title-text;
                                    text:Skin.mac && !hover.has-hover ? "" : btn.glyph;
                                    font-size:Skin.mac ? 11px : 17px;
                                }
                            }
                            hover:=TouchArea {clicked=>{root.window-action(btn.action);}}
                        }
                    }
                }
                Rectangle{
                    visible:root.chrome || root.searching || root.editing-rule;
                    height:self.visible ? 41px : 0px;
                    background:Skin.toolbar;
                    HorizontalLayout{
                        padding-left:6px;
                        padding-right:6px;
                        padding-top:5px;
                        padding-bottom:6px;
                        if !root.editing-rule:HorizontalLayout {
                            for item in root.tools:ToolbarButton {
                                tool:item;
                                compact:root.compact;
                                hover(active,pos)=>{root.hint(active,item.hint,pos);}
                                clicked=>{
                                    root.tooltip="";
                                    if item.font-picker {font-popup.show();}
                                    else if item.recent {
                                        root.files=root.recent-entries();
                                        root.recent-x=self.absolute-position.x;
                                        recent-menu.show();
                                    } else {root.tool(item.index);keys.focus();}
                                }
                            }
                        }
                        if !root.editing-rule:Rectangle {
                            horizontal-stretch:1;
                            min-width:0px;
                            preferred-width:0px;
                            Text {
                                visible:self.preferred-width + 8px <= parent.width;
                                width:parent.width - 4px;
                                horizontal-alignment:right;
                                vertical-alignment:center;
                                text:root.search-label;
                                font-size:13px;
                                color:Skin.text;
                            }
                        }
                        Rectangle{
                            width:root.editing-rule ? root.available-width - 16px : root.search-width * 1px;
                            edit:=LineEdit{
                                enabled:root.loaded || root.editing-rule;
                                width:parent.width;
                                height:24px;
                                font-size:13px;
                                placeholder-text:root.editing-rule?"章节正则，留空不修改":"搜索...";
                                edited(value)=>{if !root.editing-rule && value=="" {root.search("");}}
                                accepted(value)=>{root.apply-query();}
                                key-pressed(e)=>{
                                    if e.text==Key.Escape {root.hide-query();return accept;}
                                    if e.modifiers.control && e.text=="o" {root.command(Command.open);return accept;}
                                    if e.modifiers.control && e.text=="r" {root.focus-query(true);return accept;}
                                    if e.text==Key.F5 || e.text==Key.F11 || (e.modifiers.control && (e.text=="p" || e.text=="t")) {
                                        if !e.repeat {root.key(e.text,e.modifiers.control,e.modifiers.shift);}
                                        return accept;
                                    }
                                    return reject;
                                }
                            }
                        }
                        if !root.editing-rule:HorizontalLayout {
                            for item in root.navigation:ToolbarButton {
                                tool:item;
                                compact:root.compact;
                                hover(active,pos)=>{root.hint(active,item.hint,pos);}
                                clicked=>{root.tool(item.index);keys.focus();}
                            }
                        }
                    }
                }
                HorizontalLayout{
                    if root.sidebar:VerticalLayout{
                        width:min(root.sidebar-width * 1px, root.available-width - 166px);
                        spacing:4px;
                        if root.loaded && root.show-tabs:HorizontalLayout{
                            Button{text:"目录";primary:root.current-tab==Command.chapters;clicked=>{root.command(Command.chapters);keys.focus();}}
                            Button{text:"书签";primary:root.current-tab==Command.marks;clicked=>{root.show-marks();}}
                            Button{text:"搜索";primary:root.current-tab==Command.matches;clicked=>{root.command(Command.matches);keys.focus();}}
                        }
                        if root.sidebar:Rectangle {
                            background: root.loaded ? Skin.sidebar : Skin.base;
                            vertical-stretch:4;
                            if root.empty-hint!="":Text{
                                x:4px;y:4px;width:parent.width - 8px;
                                text:root.empty-hint;wrap:word-wrap;color:Skin.text;
                            }
                            ListView{
                                y:4px;height:max(1px, parent.height - 8px);
                                content-width:self.visible-width;
                                for item[i] in root.items:Rectangle{
                                    width:parent.visible-width;
                                    height:max(30px,item-label.preferred-height + 8px) + 2px;
                                    Rectangle{
                                        x:4px;y:0px;width:parent.width - 8px;height:parent.height - 2px;
                                        border-radius:3px;
                                        accessible-role:button;
                                        accessible-label:item;
                                        accessible-action-default=>{root.select-row(i);keys.focus();}
                                        background:i==root.selected ? (Skin.mac ? @linear-gradient(180deg,#4a83cb,#2459a8) : Skin.xp ? Skin.accent : Skin.selected) : touch.has-hover?Skin.hover:transparent;
                                        item-label:=Text{text:item;x:6px;width:parent.width - 12px;horizontal-alignment:left;wrap:word-wrap;color:i==root.selected && (Skin.xp || Skin.mac) ? Skin.accent-text : Skin.xp ? #1c4ba0 : Skin.text;}
                                        mark-menu:=PopupWindow {
                                            x:touch.mouse-x;
                                            y:touch.mouse-y;
                                            width:118px;
                                            height:42px;
                                            close-policy:close-on-click-outside;
                                            Button {
                                                x:4px;y:4px;width:110px;height:34px;
                                                text:"删除书签";
                                                clicked=>{mark-menu.close();root.delete-row(i);keys.focus();}
                                            }
                                        }
                                        touch:=TouchArea{
                                            clicked=>{root.select-row(i);if root.current-tab==Command.marks {marks-focus.focus();} else {keys.focus();}}
                                            pointer-event(e)=>{
                                                if root.current-tab==Command.marks && e.button==PointerEventButton.right && e.kind==PointerEventKind.down {
                                                    mark-menu.show();
                                                }
                                            }
                                        }
                                        Tooltip {
                                            Rectangle {
                                                width:min(500px,detail.preferred-width + 14px);
                                                height:detail.preferred-height + 10px;
                                                background:Skin.base;
                                                border-color:Skin.border;
                                                border-width:1px;
                                                detail:=Text{x:7px;width:parent.width - 14px;text:root.item-hints[i];color:Skin.text;wrap:word-wrap;}
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if root.prev-group || root.next-group:HorizontalLayout{
                            Button{enabled:root.prev-group;text:"上一组";clicked=>{root.command(Command.prev-group);keys.focus();}}
                            Button{enabled:root.next-group;text:"下一组";clicked=>{root.command(Command.next-group);keys.focus();}}
                        }
                        if root.show-clear:Button{text:root.clear-label;clicked=>{root.command(Command.clear-recent);keys.focus();}}
                    }
                    if root.sidebar:Rectangle {
                        width:6px;
                        background:drag.has-hover || drag.pressed ? Skin.hover : Skin.window;
                        Rectangle { x:2px; width:1px; background:Skin.border; }
                        drag:=TouchArea {
                            mouse-cursor:ew-resize;
                            moved=>{
                                if self.pressed {
                                    root.resize-sidebar(min((self.absolute-position.x + self.mouse-x - self.pressed-x)/1px,root.available-width/1px - 166));
                                }
                            }
                        }
                    }
                    page:=Rectangle{
                        background:root.paper == Skin.window ? transparent : root.paper;
                        if root.chrome && root.paper == Skin.window:Rectangle {
                            border-width:Skin.frame-width * 1px;
                            border-color:root.paper;
                        }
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
                            y:-round(root.scroll-y * 1px / root.physical-pixel) * root.physical-pixel;
                            height:max(1px, page.height);
                            read-only:true;
                            text:root.content;
                            font-size:root.size * 1px;
                            font-weight:300;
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
                            font-weight:block.heading ? 400 : 300;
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
                    height:31px;
                    padding-left:8px;
                    padding-right:8px;
                    spacing:6px;
                    Text{text:root.status;color:Skin.text;overflow:elide;horizontal-stretch:1;}
                    Text{text:root.search-label;color:Skin.text;}
                    Text{text:root.progress-label;color:Skin.text;}
                }
            }
        }
        recent-menu:=PopupWindow {
            x:root.recent-x;
            y:root.bar-height + 36px;
            width:320px;
            height:(max(1,root.files.length) + 1)*30px + 10px;
            close-policy:close-on-click-outside;
            Rectangle {background:Skin.base;border-width:1px;border-color:Skin.border;}
            menu-keys:=FocusScope {
                property <int> current:0;
                property <bool> confirming:false;
                init=>{self.focus();}
                function choose(index:int) {
                    if index==root.files.length && !self.confirming {
                        self.current=index;
                        self.confirming=true;
                    } else {
                        recent-menu.close();
                        keys.focus();
                        if index==root.files.length {root.clear-list();}
                        else {root.open-recent(index);}
                    }
                }
                key-pressed(e)=>{
                    if e.text==Key.Escape {recent-menu.close();keys.focus();return accept;}
                    if root.files.length>0 {
                        if e.text==Key.DownArrow {self.current=self.current==root.files.length?0:self.current+1;}
                        if e.text==Key.UpArrow {self.current=self.current==0?root.files.length:self.current - 1;}
                        if (e.text==Key.Return || e.text==Key.Space) && !e.repeat {self.choose(self.current);}
                    }
                    return accept;
                }
                VerticalLayout {
                    padding:5px;
                    if root.files.length==0:Text {height:30px;text:"（无最近文件）";color:Skin.muted;}
                    for file[i] in root.files:Rectangle{
                        height:30px;
                        background:entry.has-hover?Skin.hover:i==menu-keys.current?Skin.selected:transparent;
                        accessible-role:button;
                        accessible-label:file.name;
                        accessible-action-default=>{menu-keys.choose(i);}
                        Text{x:6px;width:parent.width - 12px;text:file.name;color:Skin.text;overflow:elide;}
                        entry:=TouchArea {mouse-cursor:pointer;clicked=>{menu-keys.choose(i);}}
                        Tooltip {
                            Rectangle {
                                width:min(500px,path-label.preferred-width + 14px);
                                height:path-label.preferred-height + 10px;
                                background:Skin.base;
                                border-color:Skin.border;
                                border-width:1px;
                                path-label:=Text{x:7px;width:parent.width - 14px;text:file.path;color:Skin.text;wrap:word-wrap;}
                            }
                        }
                    }
                    Button {
                        text:menu-keys.confirming?"确认清空 " + root.files.length + " 条最近阅读记录？":"清空列表";
                        primary:menu-keys.current==root.files.length && self.enabled;
                        enabled:root.files.length>0;
                        clicked=>{menu-keys.choose(root.files.length);}
                    }
                }
            }
        }
        font-popup:=PopupWindow {
            x:(root.width - self.width)/2;
            y:root.bar-height + 48px;
            width:320px;
            height:90px;
            close-policy:close-on-click-outside;
            Rectangle {background:Skin.window;border-width:1px;border-color:Skin.border;}
            VerticalLayout {
                padding:8px;
                spacing:5px;
                family-edit:=LineEdit{
                    text:root.family;
                    init=>{self.focus();self.select-all();}
                    placeholder-text:"字体名称，留空恢复默认";
                    accepted(value)=>{root.choose-family(value);font-popup.close();keys.focus();}
                    key-pressed(e)=>{if e.text==Key.Escape {font-popup.close();keys.focus();return accept;} return reject;}
                }
                HorizontalLayout{
                    Button{text:"设置字体";clicked=>{root.choose-family(family-edit.text);font-popup.close();keys.focus();}}
                    Button{text:"默认字体";clicked=>{root.choose-family("");font-popup.close();keys.focus();}}
                    Button{text:"取消";clicked=>{font-popup.close();keys.focus();}}
                }
            }
        }
        if root.fullscreen && root.search-feedback && !root.searching && !root.editing-rule:Rectangle {
            width:feedback.preferred-width + 16px;
            height:28px;
            x:root.width - self.width - 8px;
            y:root.height - self.height - 8px;
            background:Skin.base;
            border-color:Skin.border;
            border-width:1px;
            feedback:=Text{text:root.status;color:Skin.text;horizontal-alignment:center;vertical-alignment:center;}
        }
        if root.tooltip!="" && (root.chrome || root.searching):Rectangle{
            x:min(root.tip-x,root.width - self.width - 4px);
            y:root.bar-height + 40px;
            height:26px;
            width:hint-label.preferred-width + 12px;
            background:Skin.base;
            border-width:1px;
            border-color:Skin.border;
            hint-label:=Text{text:root.tooltip;color:Skin.text;font-size:13px;}
        }
    }
}

fn command(command: Command) -> Option<Action> {
    Some(match command {
        Command::Open => Action::Open(
            rfd::FileDialog::new()
                .add_filter("文本文件", &["txt"])
                .pick_file()?,
        ),
        Command::Recent => return None,
        Command::Chapters => Action::Tab(Tab::Chapters),
        Command::Matches => Action::Tab(Tab::Matches),
        Command::Marks => Action::Tab(Tab::Marks),
        Command::PrevGroup => Action::ListPage(-1),
        Command::NextGroup => Action::ListPage(1),
        Command::DeleteMark => Action::DeleteMark,
        Command::ClearRecent => Action::ClearRecent,
        Command::Up => Action::Lines(-3),
        Command::Down => Action::Lines(3),
        Command::Tick => Action::Tick,
    })
}

fn strings(values: impl Iterator<Item = SharedString>) -> ModelRc<SharedString> {
    Rc::new(VecModel::from(values.collect::<Vec<_>>())).into()
}

#[derive(Default)]
struct Revisions {
    #[cfg(all(feature = "tray", target_os = "linux"))]
    tray: Option<Rc<txtreader_core::tray::Indicator>>,
    toolbar: Cell<Option<(bool, bool, bool, bool)>>,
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

fn set_toolbar(ui: &Reader, s: &Screen, ink: u32) {
    let mut items = Vec::new();
    let mut navigation = Vec::new();
    for (index, tool) in Tool::ALL.into_iter().enumerate() {
        let data = tool.rgba(s.scrolling, ink, 36);
        let icon = slint::Image::from_rgba8(
            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&data, 36, 36),
        );
        let group = if matches!(tool, Tool::Next | Tool::Previous) {
            &mut navigation
        } else {
            &mut items
        };
        group.push(ToolItem {
            index: index as i32,
            label: tool.label(s.scrolling).into(),
            hint: tool.hint(s.scrolling, s.dynamic).into(),
            icon,
            enabled: s.tool_enabled(tool),
            active: tool.active(s.scrolling, s.dynamic),
            separator: tool.separator_before(),
            cell: toolbar::text_width(tool) as f32,
            font_picker: tool == Tool::Font,
            recent: tool == Tool::Recent,
        });
    }
    ui.set_tools(Rc::new(VecModel::from(items)).into());
    ui.set_navigation(Rc::new(VecModel::from(navigation)).into());
}

fn render(ui: &Reader, model: &RefCell<Desktop>, revisions: &Revisions) {
    let s = model.borrow().screen();
    let switched = revisions
        .book
        .replace(Some(s.book_revision))
        .is_some_and(|book| book != s.book_revision);
    ui.set_title_text(s.title.as_str().into());
    ui.set_show_tabs(s.show_tabs());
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
    let skin = ui.global::<Skin>();
    let state = (s.loaded, s.dynamic, s.has_matches, s.scrolling);
    let p = s.theme.reader_palette(s.paper, s.ink);
    let rgb = |value| Color::from_argb_encoded(0xff000000 | value);
    let theme_changed = skin.get_mode().as_str() != s.theme.id();
    if revisions.toolbar.replace(Some(state)) != Some(state) || skin.get_text() != rgb(p.text) {
        set_toolbar(ui, &s, p.text);
    }
    ui.set_scrolling(s.scrolling);
    ui.set_match_bg(Color::from_argb_encoded(0xff000000 | s.match_bg));
    ui.set_match_fg(Color::from_argb_encoded(0xff000000 | s.match_fg));
    ui.set_family(s.font_family.as_str().into());
    ui.set_size(s.font_size);
    ui.set_spacing(s.line_height() / s.font_size);
    ui.set_sidebar_width(s.sidebar_width);
    ui.set_heading_ink(Color::from_argb_encoded(0xff000000 | s.heading_ink));
    let scrolled = s.scroll_y != ui.get_scroll_y();
    ui.set_scroll_y(s.scroll_y);
    ui.set_letter_spacing(s.letter_spacing);
    ui.set_measure(s.width);
    ui.set_match_tint(Color::from_argb_encoded(0xff000000 | s.match_tint));
    let body_changed = revisions.body.replace(Some(s.body_revision)) != Some(s.body_revision);
    if body_changed {
        ui.invoke_dismiss_menu();
        let layout = TextMap::new(TrackedText::for_screen(&s), s.paragraph_gap());
        let tracked = &layout.tracked;
        let highlights: Vec<_> = s
            .highlights
            .iter()
            .map(|r| tracked.display(r.clone()))
            .collect();
        let active = s.active_hit.map(|i| tracked.display(i..i).start);
        ui.set_content(tracked.text.as_str().into());
        let caret = |at| layout.cursor(ui, at);
        if s.loaded && !s.body.is_empty() && ui.get_text_height() > 0. {
            let (end, rows) = layout.visible_rows(ui, s.line_height());
            let last_top = caret(tracked.text.len()).y - caret(0).y;
            model
                .borrow_mut()
                .report_rows(s.body_revision, last_top, rows);
            s.report_visible(end);
            if model.borrow().needs_reflow() {
                let _ = ui
                    .as_weak()
                    .upgrade_in_event_loop(|ui| ui.invoke_command(Command::Tick));
            }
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
                if top > ui.get_text_height() + s.line_height() + s.paragraph_gap() {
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
    if s.loaded && (body_changed || scrolled) {
        ui.window()
            .with_winit_window(|window| window.request_redraw());
    }
    ui.set_status(s.chapter_label.into());
    ui.set_search_label(s.search_label.into());
    ui.set_search_feedback(s.search_feedback);
    ui.set_progress_label(s.progress_label.into());
    if revisions.items.replace(Some(s.items_revision)) != Some(s.items_revision) {
        ui.set_empty_hint(s.empty_hint.into());
        ui.set_item_hints(strings(s.item_hints.iter().map(|v| v.as_str().into())));
        ui.set_items(strings(s.items.iter().map(|v| v.as_str().into())));
    }
    ui.set_selected(s.selected.map_or(-1, |v| v as i32));
    ui.set_sidebar(s.sidebar);
    ui.set_clear_pending(s.clear_pending);
    ui.set_fullscreen(s.fullscreen);
    if ui.window().is_fullscreen() != s.fullscreen {
        ui.window().set_fullscreen(s.fullscreen);
    }
    if s.scrolling {
        ui.set_scroll_interval(model.borrow().preferences().scroll_interval_ms());
    }
    ui.set_dynamic(s.dynamic);
    ui.set_ticking(model.borrow().needs_timer());

    if theme_changed {
        #[cfg(all(feature = "tray", target_os = "linux"))]
        if let Some(tray) = &revisions.tray {
            tray.set_theme(s.theme);
        }
        let image = slint::Image::from_rgba8(
            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                s.theme.app_icon(),
                32,
                32,
            ),
        );
        ui.set_app_icon(image);
        use txtreader_core::theme::CaptionButton;
        let bar = s.theme.caption(0.);
        ui.set_window_buttons(
            Rc::new(VecModel::from(
                bar.buttons
                    .map(|(kind, x)| {
                        let (action, glyph) = match kind {
                            CaptionButton::Close => (WindowAction::Close, "×"),
                            CaptionButton::Minimize => (WindowAction::Minimize, "−"),
                            CaptionButton::Maximize => (WindowAction::Maximize, "□"),
                        };
                        WindowButton {
                            action,
                            x,
                            glyph: glyph.into(),
                            light: rgb(kind.light()),
                        }
                    })
                    .to_vec(),
            ))
            .into(),
        );
        ui.set_button_height(bar.button_height);
        ui.set_button_width(bar.button_width);
        ui.set_title_height(bar.height);
        skin.set_mode(s.theme.id().into());
        skin.set_name(s.theme.name().into());
    }
    if theme_changed || skin.get_window() != rgb(p.window) || skin.get_text() != rgb(p.text) {
        skin.set_dark(p.text & 0xff > 0x80);
        skin.set_window(rgb(p.window));
        skin.set_title(rgb(p.title));
        skin.set_title_text(rgb(p.title_text));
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
        skin.set_selected(rgb(p.selected));
    }
    ui.set_paper(Color::from_argb_encoded(0xff000000 | s.paper));
    ui.set_ink(Color::from_argb_encoded(0xff000000 | s.ink));

    ui.set_rule(s.rule.into());
    ui.set_query(s.query.into());
    if switched {
        ui.invoke_hide_recent();
        ui.invoke_reset_query();
    }
}

#[derive(Default)]
struct TextMap {
    tracked: TrackedText,
    starts: Vec<usize>,
    offsets: Vec<usize>,
    gap: f32,
}

impl TextMap {
    fn new(tracked: TrackedText, gap: f32) -> Self {
        let text = &tracked.text;
        Self {
            starts: std::iter::once(0)
                .chain(text.match_indices('\n').map(|(i, _)| i + 1))
                .collect(),
            offsets: tracked.cursor_offsets().collect(),
            tracked,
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

    fn visible_rows(&self, ui: &Reader, height: f32) -> (usize, Vec<(usize, f64)>) {
        let text = &self.tracked;
        let limit = (ui.get_text_height() - height).max(0.);
        let first = self.cursor(ui, 0).y;
        let mut rows = Vec::new();
        let mut index = 0;
        let mut top = first;
        while top <= limit {
            index += 1;
            index += self.offsets[index..].partition_point(|&i| self.cursor(ui, i).y <= top);
            let Some(&at) = self.offsets.get(index) else {
                break;
            };
            top = self.cursor(ui, at).y;
            rows.push((text.source(at..at).start, f64::from(top - first)));
        }
        let end = self.offsets.get(index).copied().unwrap_or(text.text.len());
        (text.source(end..end).start, rows)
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
        let end = self
            .offsets
            .get(self.offsets.partition_point(|&i| i <= last))
            .copied()
            .unwrap_or(last);
        let line = self.tracked.source(start..end);
        let text = s.body.get(line.clone())?.trim_end_matches(['\r', '\n']);
        (!text.is_empty() && !text.contains('\n')).then_some(line.start..line.start + text.len())
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = Reader::new()?;
    let weak = ui.as_weak();
    ui.on_window_action(move |action| {
        let reader = weak.unwrap();
        let window = reader.window();
        match action {
            WindowAction::Close => {
                window.dispatch_event(slint::platform::WindowEvent::CloseRequested)
            }
            WindowAction::Minimize => window.set_minimized(true),
            WindowAction::Maximize => window.set_maximized(!window.is_maximized()),
        }
    });
    let weak = ui.as_weak();
    let desktop = Desktop::new(move || {
        let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_command(Command::Tick));
    });
    let state = Rc::new(RefCell::new(desktop));
    let model = state.clone();
    ui.on_suspend(move |suspended| model.borrow_mut().set_suspended(suspended));
    ui.set_row_width(toolbar::TEXT_WIDTH as f32);
    ui.set_search_width(toolbar::SEARCH_WIDTH as f32);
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
                    if ui.hide().is_ok() {
                        ui.set_tray_hidden(true);
                    }
                }
                _ if !ui.window().is_visible() => {
                    if ui.show().is_ok() {
                        ui.set_tray_hidden(false);
                    }
                }
                _ => {}
            });
        })
        .map(Rc::new);
        if let Some(indicator) = tray.clone() {
            let weak = ui.as_weak();
            ui.window().on_close_requested(move || {
                if indicator.available() {
                    weak.unwrap().set_tray_hidden(true);
                } else {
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
        let opening = matches!(a, Action::Open(_) | Action::OpenRecent(_))
            || matches!(a, Action::Item(_)) && desktop.tab() == Tab::Recent;
        desktop.dispatch(a);
        drop(desktop);
        let ui = weak.unwrap();
        render(&ui, &model, &cache);
        if opening {
            ui.invoke_reset_query();
        }
    };
    let send = dispatch.clone();
    let weak = ui.as_weak();
    ui.window().on_winit_window_event(move |window, event| {
        // X11 窗口管理器最小化时可能只发送焦点事件，窗口尺寸保持不变。
        match event {
            WindowEvent::Focused(false) => {
                let minimized = window.with_winit_window(|w| w.is_minimized()) == Some(Some(true));
                weak.unwrap().set_wm_minimized(minimized);
            }
            WindowEvent::Focused(true) | WindowEvent::Occluded(false) => {
                weak.unwrap().set_wm_minimized(false);
            }
            WindowEvent::DroppedFile(path) => {
                send(Action::DropFile(path.clone()));
                return EventResult::PreventDefault;
            }
            _ => {}
        }
        EventResult::Propagate
    });
    let send = dispatch.clone();
    ui.on_delete_row(move |i| send(Action::DeleteMarkAt(i as usize)));
    let send = dispatch.clone();
    ui.on_select_row(move |i| send(Action::Item(i as usize)));
    let send = dispatch.clone();
    ui.on_resize_sidebar(move |width| send(Action::SidebarWidth(width)));
    let send = dispatch.clone();
    ui.on_open_recent(move |i| send(Action::OpenRecent(i as usize)));
    let model = state.clone();
    ui.on_recent_entries(move || {
        let names = model
            .borrow()
            .screen()
            .recent_files
            .iter()
            .map(|file| RecentEntry {
                name: file.name.as_str().into(),
                path: file.path.as_str().into(),
            })
            .collect::<Vec<_>>();
        Rc::new(VecModel::from(names)).into()
    });
    let model = state.clone();
    let cache = revisions.clone();
    let reader = ui.as_weak();
    ui.on_clear_list(move || {
        model.borrow_mut().clear_recent_confirmed();
        render(&reader.unwrap(), &model, &cache);
    });
    let target = Rc::new(RefCell::new(None));
    let selected = target.clone();
    let weak = ui.as_weak();
    let model = state.clone();
    let cache = revisions.clone();
    ui.on_copy_text(move |a, b| {
        let s = model.borrow().screen();
        let range = cache
            .layout
            .borrow()
            .tracked
            .source(a.min(b).max(0) as usize..a.max(b).max(0) as usize);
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
                height: h,
            });
        }
    });
    let send = dispatch.clone();
    ui.on_tool(move |i| {
        let tool = Tool::ALL[i as usize];
        let action = if tool == Tool::Open {
            command(Command::Open)
        } else {
            tool.action()
        };
        if let Some(action) = action {
            send(action);
        }
    });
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
