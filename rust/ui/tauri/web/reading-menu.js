// WebKit and Chromium both split a Range into rects at visual line breaks.
// DOM offsets are UTF-16, while the reader's offsets count UTF-8 bytes.
function readingLine(body, y) {
    const bounds = body.getBoundingClientRect();
    if (y < bounds.top || y >= bounds.bottom) return null;
    const stride = parseFloat(getComputedStyle(body).lineHeight);
    // WebKit rounds line height during layout, so find the nearest rendered
    // baseline instead of accumulating the CSS line height over many rows.
    let center;
    const range = document.createRange();
    range.selectNodeContents(body);
    for (const box of range.getClientRects()) {
        if (!box.height || box.height > stride * 1.5) continue;
        const mid = box.top + box.height / 2;
        if (center === undefined || Math.abs(mid - y) < Math.abs(center - y)) center = mid;
    }
    if (center === undefined) return null;
    const nodes = document.createTreeWalker(body, NodeFilter.SHOW_TEXT);
    const bytes = new TextEncoder();
    let offset = 0, start, end;
    while (nodes.nextNode()) {
        const node = nodes.currentNode;
        function boundary(target) {
            let lo = 0, hi = node.length;
            while (lo < hi) {
                const mid = (lo + hi) >>> 1;
                range.setStart(node, mid);
                range.setEnd(node, mid + 1);
                // WebKit includes a zero-width rect from the preceding line
                // for the first character after a newline.
                const boxes = range.getClientRects();
                const rect = boxes[boxes.length - 1] ?? range.getBoundingClientRect();
                if (rect.top + rect.height / 2 < target) lo = mid + 1;
                else hi = mid;
            }
            return lo;
        }
        const first = boundary(center - stride / 2), after = boundary(center + stride / 2);
        if (after > first) {
            start ??= offset + bytes.encode(node.data.slice(0, first)).length;
            end = offset + bytes.encode(node.data.slice(0, after).replace(/\r?\n$/, "")).length;
        }
        if (after < node.length) break;
        offset += bytes.encode(node.data).length;
    }
    return start === undefined ? null : [start, end];
}

// Measure text nodes rather than element boxes, which also include paragraph spacing.
function visibleEnd(body) {
    const bottom = body.parentElement.getBoundingClientRect().bottom;
    const range = document.createRange();
    const nodes = document.createTreeWalker(body, NodeFilter.SHOW_TEXT);
    const bytes = new TextEncoder();
    let offset = 0;
    while (nodes.nextNode()) {
        const node = nodes.currentNode;
        if (!node.length) continue;
        range.selectNodeContents(node);
        if (range.getBoundingClientRect().bottom > bottom) {
            let lo = 0, hi = node.length;
            while (lo < hi) {
                const mid = (lo + hi) >>> 1;
                range.setStart(node, mid);
                range.setEnd(node, mid + 1);
                const boxes = range.getClientRects();
                const rect = boxes[boxes.length - 1] ?? range.getBoundingClientRect();
                if (rect.bottom <= bottom) lo = mid + 1;
                else hi = mid;
            }
            const end = offset + bytes.encode(node.data.slice(0, lo)).length;
            if (end) return end;
            return readingLine(body, body.getBoundingClientRect().top)?.[1] ?? 0;
        }
        offset += bytes.encode(node.data).length;
    }
    return offset;
}

function installReadingMenu(send) {
    const reader = document.getElementById("reader");
    const menu = document.createElement("div");
    menu.className = "reading-menu";
    menu.setAttribute("role", "group");
    menu.setAttribute("aria-label", "正文操作");
    menu.hidden = true;
    reader.append(menu);
    const close = () => { menu.hidden = true; menu.replaceChildren(); };
    function item(text, enabled, run) {
        const button = document.createElement("button");
        button.textContent = text;
        button.disabled = !enabled;
        button.onmousedown = event => event.preventDefault();
        button.onclick = () => { close(); run(); };
        menu.append(button);
    }
    function show(event) {
        menu.hidden = false;
        menu.style.left = Math.max(0, Math.min(event.clientX, innerWidth - menu.offsetWidth)) + "px";
        menu.style.top = Math.max(0, Math.min(event.clientY, innerHeight - menu.offsetHeight)) + "px";
    }
    document.addEventListener("contextmenu", event => {
        const entry = event.target.closest('#list[data-marks=true] button');
        if (entry) {
            event.preventDefault();
            close();
            const list = entry.parentElement;
            const row = Array.prototype.indexOf.call(list.children, entry);
            const revision = Number(list.dataset.revision);
            menu.setAttribute("aria-label", "书签操作");
            item("删除书签", true, () => send(["delete", row, 0, revision]));
            show(event);
            return;
        }
        menu.setAttribute("aria-label", "正文操作");
        if (!event.target.closest("article")) return;
        event.preventDefault();
        close();
        const body = document.getElementById("body");
        if (!body?.dataset.revision) return;
        const revision = Number(body.dataset.revision);
        const line = readingLine(body, event.clientY);
        const marked = line && JSON.parse(body.dataset.bookmarks).some(
            byte => byte === line[0] || (byte > line[0] && byte < line[1])
        );
        const selection = window.getSelection();
        const selected = !selection.isCollapsed && body.contains(selection.anchorNode)
            && body.contains(selection.focusNode) && selection.getRangeAt(0).cloneRange();
        item(marked ? "删除书签" : "添加书签", !!line, () => send(["mark", ...line, revision]));
        item("书签列表", true, () => send(["marks", 0, 0, revision]));
        item("复制", !!selected, () => {
            selection.removeAllRanges();
            selection.addRange(selected);
            document.execCommand("copy");
        });
        show(event);
    });
    document.addEventListener("mousedown", event => {
        if (!menu.hidden && !menu.contains(event.target)) close();
    }, true);
    document.addEventListener("keydown", event => {
        if (menu.hidden) return;
        close();
        if (event.key === "Escape") {
            event.preventDefault();
            event.stopImmediatePropagation();
        }
    }, true);
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    document.addEventListener("scroll", close, true);
    const body = document.getElementById("body");
    function measure() {
        if (!body.dataset.revision || !body.clientHeight) return;
        send(["visible", visibleEnd(body), 0, Number(body.dataset.revision)]);
    }
    const observer = new MutationObserver(() => {
        close();
        body.parentElement.scrollTop = 0;
        measure();
    });
    observer.observe(body, {attributeFilter: ["data-revision"]});
    const sizes = new ResizeObserver(measure);
    sizes.observe(body);
    sizes.observe(body.parentElement);
    measure();
}
