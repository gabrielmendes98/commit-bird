import { downloadPanel } from "./lib/platform";

// Guide visitors to instructions only. Explicit platform links stay unchanged.
const panel = downloadPanel(navigator);
if (panel !== "#platforms") {
    for (const link of document.querySelectorAll<HTMLAnchorElement>('a[href="#platforms"]')) {
        if (!link.closest("#download")) link.setAttribute("href", panel);
    }
}

// Keep the native link, including modified clicks and cross-origin attachments.
// A browser can report the request, not whether the user saved the file.
for (const link of document.querySelectorAll<HTMLAnchorElement>(
    "#download .dl-action[download]:not([data-mac])",
)) {
    link.addEventListener("click", (event) => {
        if (
            event.defaultPrevented ||
            event.button !== 0 ||
            event.ctrlKey ||
            event.metaKey ||
            event.shiftKey ||
            event.altKey
        )
            return;
        // Let the browser start the file request before switching to the guide.
        setTimeout(() => {
            location.hash = "install";
        }, 0);
    });
}
