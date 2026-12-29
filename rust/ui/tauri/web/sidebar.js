// WebKitGTK continuously repaints the sidebar as its overlay scrollbar fades.
if (navigator.platform.startsWith("Linux")) document.documentElement.classList.add("static-sidebar-scrollbar");

// The entire list is one Tab stop, even with 200 results. Use native focus so
// assistive technology announces each item without changing the reading position.
document.addEventListener("keydown", event => {
    const item = event.target.closest("#list button");
    if (!item || event.isComposing || event.altKey || event.metaKey || event.ctrlKey) return;
    let next;
    switch (event.key) {
        case "ArrowUp": next = item.previousElementSibling; break;
        case "ArrowDown": next = item.nextElementSibling; break;
        case "Home": next = item.parentElement.firstElementChild; break;
        case "End": next = item.parentElement.lastElementChild; break;
        default: return;
    }
    event.preventDefault();
    event.stopPropagation();
    next?.focus();
}, true);

function watchSidebarWidth(save) {
    const limit = splitter => Math.max(160, splitter.parentElement.clientWidth - splitter.offsetWidth - 160);
    const observe = () => {
        const splitter = document.getElementById("splitter");
        if (!splitter) return;
        splitter.setAttribute("aria-valuemax", limit(splitter));
        splitter.setAttribute("aria-valuenow", splitter.previousElementSibling.offsetWidth);
    };
    new ResizeObserver(observe).observe(document.querySelector("main"));
    new MutationObserver(observe).observe(document.querySelector("main"), {childList: true});
    observe();
    document.addEventListener("pointerdown", event => {
        if (event.button !== 0 || event.target.id !== "splitter") return;
        event.preventDefault();
        const splitter = event.target;
        const side = splitter.previousElementSibling;
        const start = event.clientX;
        const width = side.offsetWidth;
        splitter.setPointerCapture(event.pointerId);
        splitter.onpointermove = move => {
            const next = Math.max(160, Math.min(limit(splitter), width + move.clientX - start));
            side.style.width = next + "px";
        };
        splitter.onlostpointercapture = () => {
            splitter.onpointermove = splitter.onlostpointercapture = null;
            const next = side.offsetWidth;
            side.style.removeProperty("width");
            if (next && next !== width) {
                side.parentElement.style.setProperty("--sidebar-width", next + "px");
                save(next);
            }
        };
    });
    document.addEventListener("keydown", event => {
        if (event.target.id !== "splitter") return;
        const side = event.target.previousElementSibling;
        const max = limit(event.target);
        let width = side.offsetWidth;
        switch (event.key) {
            case "ArrowLeft": width -= 10; break;
            case "ArrowRight": width += 10; break;
            case "Home": width = 160; break;
            case "End": width = max; break;
            default: return;
        }
        event.preventDefault();
        event.stopPropagation();
        save(Math.max(160, Math.min(width, max)));
    }, true);
}
