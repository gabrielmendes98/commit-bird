// Everything the demo can show is already in the prerendered page. No account discovery.
function switcher(root: HTMLElement) {
    const get = <T extends HTMLElement = HTMLElement>(selector: string) =>
        root.querySelector<T>(selector)!;
    const app = get<HTMLFieldSetElement>(".ws-app");
    const main = get(".ws-window");
    const picker = get(".ws-picker");
    const intro = get<HTMLButtonElement>(".ws-cta");
    const plus = get<HTMLButtonElement>("[data-add]");
    const replay = get<HTMLButtonElement>("[data-reset]");
    const account = get<HTMLSelectElement>("select");
    const status = get(".ws-stage > [role=status]");
    const tiles = Array.from(main.querySelectorAll<HTMLButtonElement>("[data-workspace]"));
    const panels = main.querySelectorAll<HTMLElement>("[data-panel]");
    const choices = picker.querySelectorAll<HTMLElement>("[data-candidate]");
    const initial = tiles.filter((tile) => !tile.hidden);
    const start = get<HTMLButtonElement>("[data-workspace][aria-pressed=true]");
    let active = start;
    let opener = intro;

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

    function listChoices() {
        let available = false;
        for (const row of choices) {
            row.hidden = row.dataset.account !== account.value;
            const added = tiles.some(
                (tile) => tile.dataset.workspace === row.dataset.candidate && !tile.hidden,
            );
            row.querySelector("button")!.hidden = added;
            row.querySelector<HTMLElement>(".ws-added")!.hidden = !added;
            if (!row.hidden && !added) available = true;
        }
        get(".ws-picker-foot [role=status]").hidden = available;
    }

    function open(button: HTMLButtonElement) {
        opener = button;
        const current = get(`[data-panel="${active.dataset.workspace}"]`);
        account.value = current.dataset.account ?? account.options[0]!.value;
        listChoices();
        intro.setAttribute("aria-expanded", "true");
        main.hidden = true;
        picker.hidden = false;
        // On a phone the button may be visible while the picker is still below the fold.
        if (app.offsetHeight < window.innerHeight) {
            app.scrollIntoView({ block: "nearest", behavior: "instant" });
        }
        account.focus();
    }

    function close(target: HTMLButtonElement) {
        picker.hidden = true;
        main.hidden = false;
        intro.setAttribute("aria-expanded", "false");
        target.focus();
    }

    function show(tile: HTMLButtonElement, added = false) {
        active = tile;
        for (const button of tiles) button.setAttribute("aria-pressed", String(button === active));
        for (const panel of panels) {
            panel.hidden = panel.dataset.panel !== active.dataset.workspace;
            if (panel.hidden) continue;
            panel.toggleAttribute("data-new", added);
            panel.removeAttribute("data-project-view");
            for (const tab of panel.querySelectorAll<HTMLElement>("[data-view]")) {
                tab.setAttribute("aria-pressed", String(tab.dataset.view === "board"));
            }
            const notice = panel.querySelector(".ws-note span:last-child")!;
            status.textContent = [
                added ? notice.textContent : "",
                panel.querySelector("h3")!.textContent,
                panel.querySelector("[data-view=board]")!.textContent,
            ]
                .filter(Boolean)
                .join(" · ");
        }
    }

    document.querySelector('.hero-actions [href="#outcomes"]')?.addEventListener("click", () => {
        const alerts = document.querySelector<HTMLInputElement>(
            'input[name="decision"][value="alerts"]',
        );
        if (alerts) alerts.checked = true;
    });
    document.querySelector("[data-follow-ticket]")?.addEventListener("click", () => {
        picker.hidden = true;
        main.hidden = false;
        intro.setAttribute("aria-expanded", "false");
        show(start);
    });
    account.addEventListener("change", listChoices);
    root.addEventListener("keydown", (event) => {
        if (event.key === "Escape" && !picker.hidden) {
            event.preventDefault();
            close(opener);
        }
    });

    root.addEventListener("click", (event) => {
        const button = event.target instanceof Element && event.target.closest("button");
        if (!button) return;
        if (button === intro || button === plus) {
            if (picker.hidden) open(button);
            else close(opener);
        } else if (button.hasAttribute("data-done")) {
            close(opener);
        } else if (button.hasAttribute("data-workspace")) {
            if (event.detail && button !== active) lift();
            show(button);
        } else if (button.dataset.view) {
            const panel = button.closest<HTMLElement>("[data-panel]")!;
            panel.toggleAttribute("data-project-view", button.dataset.view === "projects");
            for (const tab of panel.querySelectorAll("[data-view]"))
                tab.setAttribute("aria-pressed", String(tab === button));
        } else if (button === replay) {
            for (const tile of tiles) tile.hidden = !initial.includes(tile);
            show(start);
            if (event.detail) lift();
        } else {
            const candidate = button.closest<HTMLElement>("[data-candidate]");
            const tile = tiles.find((t) => t.dataset.workspace === candidate?.dataset.candidate);
            if (!tile || !tile.hidden) return;
            plus.before(tile);
            tile.hidden = false;
            show(tile, true);
            close(tile);
            if (event.detail) lift();
        }
    });
    app.disabled = false;
    intro.hidden = plus.hidden = replay.hidden = false;
}

const demo = document.querySelector<HTMLElement>(".ws-demo");
if (demo) switcher(demo);
