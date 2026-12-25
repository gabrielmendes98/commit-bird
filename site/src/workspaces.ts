// Everything the demo can show is already in the prerendered page. No account discovery.
function switcher(root: HTMLElement) {
    const get = <T extends HTMLElement = HTMLElement>(selector: string) =>
        root.querySelector<T>(selector)!;
    const app = get<HTMLFieldSetElement>(".ws-app");
    const select = get<HTMLSelectElement>("select");
    const panels = root.querySelectorAll<HTMLElement>("[data-panel]");
    const status = get(".ws-stage > [role=status]");

    // Briefly spread the strands on first sight and on a pointer-driven switch.
    // A second switch simply holds the wings open a little longer.
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    let timer: number;
    function lift() {
        if (reduced.matches) return;
        root.dataset.lift = "";
        clearTimeout(timer);
        timer = window.setTimeout(() => delete root.dataset.lift, 500);
    }
    if ("IntersectionObserver" in window) {
        const entry = new IntersectionObserver(
            ([item]) => {
                if (item?.isIntersecting && item.intersectionRatio >= 0.45) {
                    entry.disconnect();
                    lift();
                }
            },
            { threshold: 0.45 },
        );
        entry.observe(root);
    }

    function show(details = false) {
        for (const panel of panels) {
            panel.hidden = panel.dataset.panel !== select.value;
            panel.toggleAttribute("data-project-view", details);
            for (const button of panel.querySelectorAll<HTMLButtonElement>("[data-view]")) {
                button.setAttribute(
                    "aria-pressed",
                    String((button.dataset.view === "projects") === details),
                );
            }
            if (!panel.hidden) {
                status.textContent = [
                    select.selectedOptions[0]?.label,
                    panel.querySelector("h3")?.textContent,
                ].join(" · ");
            }
        }
    }

    select.addEventListener("change", () => {
        show();
        lift();
    });
    root.addEventListener("click", (event) => {
        const button =
            event.target instanceof Element && event.target.closest<HTMLElement>("[data-view]");
        if (button) show(button.dataset.view === "projects");
    });
    document.querySelector("[data-follow-ticket]")?.addEventListener("click", () => {
        select.value = "amber";
        show();
    });
    show();
    app.disabled = false;
}

const demo = document.querySelector<HTMLElement>(".ws-demo");
if (demo) switcher(demo);
