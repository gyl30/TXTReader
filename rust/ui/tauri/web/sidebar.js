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

document.addEventListener("click", event => {
    const more = document.querySelector("#more[open]");
    if (more && !event.target.closest("summary")) more.open = false;
}, true);
document.addEventListener("keydown", event => {
    const more = document.querySelector("#more[open]");
    if (more && event.key === "Escape") {
        more.open = false;
        more.querySelector("summary").focus();
        event.preventDefault();
        event.stopPropagation();
    }
}, true);

function watchSidebarWidth(save) {
    document.addEventListener("mousedown", event => {
        const side = event.target.closest("aside");
        if (!side || event.button !== 0) return;
        const before = side.style.width;
        document.addEventListener("mouseup", () => {
            if (side.isConnected && side.offsetWidth && before !== side.style.width) save(side.offsetWidth);
        }, { once: true });
    });
}
