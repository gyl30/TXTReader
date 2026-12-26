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
