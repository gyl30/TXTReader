"use strict";
const $ = selector => document.querySelector(selector);
const body = $("#body"), article = $("article"), query = $("#query"), dialog = $('dialog[aria-label="章节规则"]'), fontDialog = $("#choose-font");
let state, timer, pending = Promise.resolve();
function update(op, arg) {
    const request = arg === undefined ? op : { [op]: arg };
    pending = pending.then(() => window.__TAURI__.core.invoke("update", {
        request, known: state ? [state.body_revision, state.items_revision] : null
    }))
        .then(render).catch(error => { $("#status").textContent = String(error); });
}
window.refresh = () => update("Refresh");
function windowAction(action) {
    window.__TAURI__.core.invoke("window_action", { action })
        .catch(error => { $("#status").textContent = String(error); });
}
$(".caption").onmousedown = event => {
    if (event.button === 0) windowAction(event.detail === 2 ? "Maximize" : "Drag");
};
$(".minimize").onclick = () => windowAction("Minimize");
$(".maximize").onclick = () => windowAction("Maximize");
$(".close").onclick = () => windowAction("Close");
for (const direction of ["North", "South", "East", "West", "NorthEast", "NorthWest", "SouthEast", "SouthWest"]) {
    const edge = document.createElement("i");
    edge.className = "edge " + direction;
    edge.onmousedown = event => {
        if (event.button === 0) windowAction({ Resize: direction });
    };
    document.body.append(edge);
}
function setTheme({ theme, palette }, changed) {
    document.body.dataset.theme = theme;
    for (const [key, value] of Object.entries(palette)) {
        const css = key === "frame_width" ? value + "px" : "#" + value.toString(16).padStart(6, "0");
        document.body.style.setProperty("--" + key, css);
    }
    if (!changed) return;
    window.__TAURI__.core.invoke("app_icon", { theme }).then(svg => {
        if (state?.theme === theme) $(".caption img").src = "data:image/svg+xml," + encodeURIComponent(svg);
    });
}
function render(screen) {
    const old = state;
    if (old && old.book_revision !== screen.book_revision) {
        $("#recent-menu")?.close();
        if (dialog.open) dialog.close("cancel");
        $("#regex").value = "";
        query.value = screen.query;
        window.getSelection().removeAllRanges();
        focusSearch();
    }
    document.body.classList.toggle("full", screen.fullscreen);
    if (screen.theme !== old?.theme || screen.paper !== old?.paper) setTheme(screen,screen.theme !== old?.theme);
    if (screen.title !== old?.title) $(".caption strong").textContent = screen.title.replace(/(?:\.txt)? · TXTReader$/i, "");
    if (screen.fullscreen !== old?.fullscreen && old) focusSearch();
    if (screen.loaded !== old?.loaded) {
        query.disabled = !screen.loaded;
        for (const button of document.querySelectorAll('[data-op="Contents"], [data-op="Dynamic"], #auto')) {
            button.disabled = !screen.loaded;
        }
    }
    $("aside section").hidden = screen.tab === "Chapters" && !screen.has_matches;
    $('[data-op="Background"]').disabled = !screen.loaded || screen.dynamic;
    $('[data-op="Dynamic"]').classList.toggle("active", screen.dynamic);
    const dynamic = $('[data-op="Dynamic"]');
    dynamic.title = screen.dynamic_hint;
    dynamic.setAttribute("aria-label", screen.dynamic_hint);
    $("aside").hidden = !screen.sidebar;
    $("#splitter").setAttribute("aria-valuenow", screen.sidebar_width);
    if (screen.sidebar_width !== old?.sidebar_width) $("main").style.setProperty("--sidebar-width", screen.sidebar_width + "px");
    $('[data-op="Dynamic"]').setAttribute("aria-pressed", screen.dynamic);
    $('[data-op="Contents"]').setAttribute("aria-pressed", screen.sidebar);
    if (screen.scroll_y !== old?.scroll_y) {
        article.style.setProperty("--scroll-y", screen.scroll_y + "px");
        article.classList.toggle("scrolling", screen.scroll_y > 0);
    }
    if (screen.scrolling !== old?.scrolling) {
        const auto = $("#auto");
        auto.setAttribute("aria-pressed", screen.scrolling);
        auto.classList.toggle("active", screen.scrolling);
        describe(auto, screen.scrolling ? stopButton : scrollButton);

    }
    $("#prev").disabled = $("#next").disabled = !screen.has_matches;
    if (screen.status !== old?.status || screen.chapter_label !== old?.chapter_label) {
        $("#status").textContent = screen.chapter_label;
        $("#status").title = screen.status;
        $("#search-status").textContent = screen.search_label;
        $("#progress-status").textContent = screen.progress_label;
    }
    $("footer").hidden = !screen.loaded && !screen.status;
    for (const prop of ["paper", "ink", "heading_ink", "match_bg", "match_fg", "match_tint"]) {
        if (screen[prop] !== old?.[prop]) article.style.setProperty("--" + prop, "#" + screen[prop].toString(16).padStart(6, "0"));
    }
    if (screen.body_revision !== old?.body_revision || screen.loaded !== old?.loaded) body.dataset.revision = screen.loaded ? screen.body_revision : "";
    body.dataset.bookmarks = JSON.stringify(screen.bookmarks);
    if (screen.font_family !== old?.font_family) {
        $("#font").value = screen.font_family;
        body.style.fontFamily = screen.font_family ? CSS.escape(screen.font_family) : "";
    }
    body.style.fontSize = screen.font_size + "px";
    body.style.lineHeight = screen.line_height + "px";
    article.style.fontSize = screen.font_size + "px";
    body.style.setProperty("--heading-space", screen.heading_space + "px");
    body.style.setProperty("--paragraph-gap", screen.paragraph_gap + "px");
    body.style.letterSpacing = screen.letter_spacing + "px";
    body.style.maxWidth = screen.width + "px";
    if (screen.body_revision !== old?.body_revision) {
        body.replaceChildren();
        const bytes = new TextEncoder().encode(screen.body);
        const decoder = new TextDecoder("utf-8", { ignoreBOM: true });
        const headings = new Set(screen.headings);
        let pos = 0, hit = 0;
        while (pos < bytes.length) {
            const newline = bytes.indexOf(10, pos);
            const stop = newline < 0 ? bytes.length : newline + 1;
            const paragraph = document.createElement("span");
            if (headings.has(pos)) paragraph.classList.add("heading");
            if ((pos || screen.indent) && !/^\s/.test(decoder.decode(bytes.subarray(pos, stop)))) {
                paragraph.classList.add("indent");
            }
            while (pos < stop) {
                const next = screen.highlights[hit];
                if (!next || next.start >= stop) {
                    paragraph.append(decoder.decode(bytes.subarray(pos, stop)));
                    pos = stop;
                    break;
                }
                if (pos < next.start) paragraph.append(decoder.decode(bytes.subarray(pos, next.start)));
                const mark = document.createElement("mark");
                if (next.start === screen.active_hit) mark.className = "current";
                mark.textContent = decoder.decode(bytes.subarray(Math.max(pos, next.start), Math.min(stop, next.end)));
                paragraph.append(mark);
                pos = Math.min(stop, next.end);
                if (pos === next.end) hit++;
            }
            body.append(paragraph);
        }
        article.scrollTop = 0;
    }
    if (query !== document.activeElement && old?.query !== screen.query) query.value = screen.query;
    for (const button of document.querySelectorAll("section [data-op]")) {
        button.classList.toggle("active", screen.tab === button.dataset.op);
        button.setAttribute("aria-pressed", screen.tab === button.dataset.op);
    }
    const paged = screen.can_prev_group || screen.can_next_group;
    const clear = $('[data-op="ClearRecent"]'), remove = $('[data-op="Delete"]');
    clear.hidden = screen.tab !== "Recent" || !screen.clear_count;
    if (clear.textContent !== screen.clear_label) clear.textContent = screen.clear_label;
    remove.hidden = screen.tab !== "Marks";
    remove.disabled = screen.selected === null;
    $("#actions").hidden = !paged && clear.hidden && remove.hidden;
    $("#back").hidden = $("#forward").hidden = !paged;
    $("#back").disabled = !screen.can_prev_group;
    $("#forward").disabled = !screen.can_next_group;
    const list = $("#list");
    const replaced = screen.items_revision !== old?.items_revision;
    if (replaced) {
        const hint = $("#empty-hint");
        hint.textContent = screen.empty_hint;
        hint.hidden = !screen.empty_hint;
        list.dataset.marks = screen.tab === "Marks";
        list.dataset.revision = screen.items_revision;
        list.replaceChildren(...screen.items.map((text, index) => {
            const button = document.createElement("button");
            button.textContent = text;
            button.title = screen.item_hints[index];
            button.tabIndex = -1;
            button.onclick = () => update("Item", index);
            return button;
        }));
    }
    if (replaced || screen.selected !== old?.selected) {
        const previous = list.querySelector('[tabindex="0"]');
        if (previous) previous.tabIndex = -1;
        previous?.classList.remove("active");
        previous?.removeAttribute("aria-current");
        const selected = list.children[screen.selected];
        const entry = selected ?? list.firstElementChild;
        if (entry) entry.tabIndex = 0;
        selected?.classList.add("active");
        selected?.setAttribute("aria-current", "true");
        selected?.scrollIntoView({block: "nearest"});
    }
    state = screen;
    clearTimeout(timer);
    if (screen.busy || screen.scrolling || screen.dynamic) timer = setTimeout(() => update("Tick"), screen.scrolling ? 25 : 100);
}
let scrollButton, stopButton;
function describe(button, {label, hint, svg, separator, width}) {
    button.title = hint;
    button.setAttribute("aria-label", hint);
    button.classList.toggle("separator", separator);
    button.style.width = width + "px";
    // The SVG comes exclusively from the built-in reader assets.
    button.innerHTML = svg;
    const text = document.createElement("span");
    text.textContent = label;
    button.append(text);
}
async function initialize() {
    const [tools, stop] = await window.__TAURI__.core.invoke("toolbar");
    stopButton = stop;
    for (const spec of tools) {
        const {tool} = spec;
        const button = document.createElement("button");
        button.type = "button";
        button.dataset.op = tool;
        describe(button, spec);
        if (tool === "Font") button.onclick = () => {
            fontDialog.returnValue = "";
            fontDialog.showModal();
        };
        else if (tool === "Open") button.onclick = () => update("Open");
        else if (tool === "Recent") {
            button.id = "recent";
            button.setAttribute("aria-haspopup", "dialog");
            button.onclick = async () => {
                if (!state) return;
                const files = state.recent_files;
                const index = await chooseRecent(files);
                if (index !== null) update(index === files.length ? "ConfirmClear" : "OpenRecent", index);
            };
        }
        else button.onclick = () => update("Toolbar", tool);
        if (tool === "Scroll") {
            scrollButton = spec;
            button.id = "auto";
        }
        const match = tool === "Previous" || tool === "Next";
        if (match) button.id = tool === "Previous" ? "prev" : "next";
        $(match ? "#searchbar" : "header").append(button);
    }
    window.refresh();
    update("Resize", [body.clientWidth, article.clientHeight]);
}
document.querySelectorAll("aside [data-op]").forEach(button => {
    button.onclick = () => update(button.dataset.op, button.dataset.n ? Number(button.dataset.n) : undefined);
});
$("#searchbar").onsubmit = event => {
    event.preventDefault();
    if (state?.fullscreen || !query.value) focusSearch();
    else article.focus();
    update("Search", query.value);
};

function focusSearch(active = false) {
    $("#searchbar").hidden = document.body.classList.contains("full") && !active;
    if (active) { query.focus(); query.select(); }
    else (article.hidden ? $("#reader") : article).focus();
}
fontDialog.onclose = () => {
    if (fontDialog.returnValue === "apply") update("FontFamily", $("#font").value.trim());
    else $("#font").value = state.font_family;
};
function editRule() {
    if (!state) return;
    $("#regex").value = state.rule;
    dialog.returnValue = "";
    dialog.showModal();
}
dialog.onclose = () => { if (dialog.returnValue === "apply") update("Rule", $("#regex").value); };
query.oninput = () => { if (!query.value) update("Search", ""); };
document.onkeydown = event => {
    if (dialog.open || fontDialog.open || event.isComposing) return;
    const key = event.key.toLowerCase(), ctrl = event.ctrlKey || event.metaKey;
    if (key === "escape" && !state?.clear_pending && (document.activeElement === query || (state?.fullscreen && !$("#searchbar").hidden))) {
        focusSearch(); event.preventDefault(); return;
    }
    if (event.target.matches("input:not([type=range])")) {
        const shortcut = ctrl ? ["o", "r", "p", "t"].includes(key) : key === "f5" || key === "f11";
        if (event.target !== query || !shortcut) return;
    }
    if (event.repeat && (ctrl ? ["p","t"].includes(key) : key === "f5" || key === "f11")) {
        event.preventDefault();
        return;
    }
    if (key === "delete" && !event.repeat && !ctrl && !event.altKey && !event.shiftKey &&
        event.target.matches("#list button.active") && state?.tab === "Marks" && state.sidebar) {
        event.preventDefault();
        update("Delete");
        return;
    }
    if (key === " " && event.target.closest("button")) return;
    if (ctrl && key === "o") update("Open");
    else if (ctrl && key === "r") editRule();
    else if (!ctrl && key === "'") {
        update("Key", [key, false, event.shiftKey]);
        pending.then(() => {
            if (state?.tab === "Marks" && state.sidebar) $("#list button.active")?.focus();
        });
    } else if (key === "/") {
        focusSearch(true);
    } else if (ctrl ? ["d","u","f","b","p","t"].includes(key) :
        ["j","k","g","[","]","n","m","escape","f5","f11","pageup","pagedown","home","end","arrowup","arrowdown"," "].includes(key)) {
        update("Key",[key.replace(/^arrow/,""),ctrl,event.shiftKey]);
    } else return;
    event.preventDefault();
};
installReadingMenu(([kind, start, end, revision]) => {
    if (kind === "visible") {
        window.__TAURI__.core.invoke("report_visible", { revision, end: start })
            .then(reflow => { if (reflow && state?.body_revision === revision) update("Tick"); })
            .catch(error => { $("#status").textContent = String(error); });
    } else if (kind === "marks") update("Marks");
    else if (kind === "delete") update("DeleteAt", [start, revision]);
    else update("MarkAt", [start, end, revision]);
});
article.onwheel = event => {
    if (!event.deltaY || event.ctrlKey) return;
    event.preventDefault();
    update("Lines", Math.sign(event.deltaY)*3);
};
new ResizeObserver(([entry]) => {
    const {width, height} = entry.contentRect;
    if (scrollButton && width && height) update("Resize", [width, height]);
}).observe(article);
watchSidebarWidth(width => update("SidebarWidth", width));
initialize().catch(error => { $("#status").textContent = String(error); });
