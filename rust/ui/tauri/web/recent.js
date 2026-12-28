// The two WebViews share the same keyboard and light-dismiss behavior.
// A modal dialog in the top layer never changes the reader's layout.
function chooseRecent(files) {
    const anchor = document.querySelector("#recent");
    if (!anchor || document.querySelector("#recent-menu")) return Promise.resolve(null);
    const menu = document.createElement("dialog");
    menu.id = "recent-menu";
    menu.setAttribute("aria-label", "最近阅读");
    const rect = anchor.getBoundingClientRect();
    menu.style.left = rect.left + "px";
    menu.style.top = rect.bottom + "px";
    const title = anchor.title;
    anchor.removeAttribute("title");
    anchor.setAttribute("aria-expanded", "true");
    const add = (label, activate) => {
        const item = document.createElement("button");
        item.type = "button";
        item.textContent = label;
        item.disabled = !activate;
        item.onclick = activate;
        menu.append(item);
        return item;
    };
    let result = null;
    if (!files.length) add("（无最近文件）");
    files.forEach(({ name, path }, index) => {
        const item = add(name, () => {
            result = index;
            menu.close();
        });
        item.dataset.path = path;
        item.setAttribute("aria-description", path);
    });
    const clear = add("清空列表", files.length ? () => {
        menu.replaceChildren();
        const message = document.createElement("p");
        message.textContent = "清空 " + files.length + " 条最近阅读记录？保留原文件、阅读进度和书签。";
        menu.append(message);
        add("取消", () => menu.close()).focus();
        add("确认清空", () => {
            result = files.length;
            menu.close();
        });
    } : null);
    clear.className = "clear-recent";
    menu.onkeydown = event => {
        event.stopPropagation();
        if (event.isComposing) return;
        const items = [...menu.querySelectorAll("button:enabled")];
        const current = items.indexOf(document.activeElement);
        let next;
        switch (event.key) {
            case "Escape": menu.close(); break;
            case "ArrowDown": next = current + 1; break;
            case "ArrowUp": next = current - 1; break;
            case "Home": next = 0; break;
            case "End": next = items.length - 1; break;
            default: return;
        }
        event.preventDefault();
        if (items.length && next !== undefined) items[(next + items.length) % items.length].focus();
    };
    menu.onpointerdown = event => {
        const bounds = menu.getBoundingClientRect();
        if (event.clientX < bounds.left || event.clientX > bounds.right ||
            event.clientY < bounds.top || event.clientY > bounds.bottom) menu.close();
    };
    document.getElementById("reader").append(menu);
    return new Promise(resolve => {
        menu.onclose = () => {
            menu.remove();
            anchor.title = title;
            anchor.setAttribute("aria-expanded", "false");
            anchor.focus();
            resolve(result);
        };
        menu.showModal();
        menu.style.setProperty("--path-left", (menu.getBoundingClientRect().right + 6) + "px");
    });
}
