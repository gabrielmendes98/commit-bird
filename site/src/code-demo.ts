// Each action advances a fictional example. Nothing is executed or persisted.
type Start = "local" | "ticket";
const afterReview = {
    finding: "fixed",
    fixed: "passed",
    passed: "draft",
    draft: "opened",
} as const;
type Step = Start | keyof typeof afterReview | "opened";

function initCodeDemo(root: HTMLElement) {
    const get = <T extends Element = HTMLElement>(selector: string) =>
        root.querySelector<T>(selector)!;
    const demo = get<HTMLFieldSetElement>(".cd-demo");
    const studio = get(".cd-studio");
    const review = get(".cd-review");
    const pull = get(".cd-pull");
    const starts = demo.querySelectorAll<HTMLButtonElement>("[data-source]");
    const tools = demo.querySelectorAll<HTMLButtonElement>("[data-tool]");
    const screens = demo.querySelectorAll<HTMLElement>("[data-steps]");
    const roles = demo.querySelectorAll<HTMLElement>("[data-by]");
    const status = get("[role=status]");
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    let start: Start = "local";
    let step: Step = start;
    let author = "claude";
    let animations: Animation[] = [];

    function stop() {
        animations.forEach((animation) => animation.cancel());
        animations = [];
    }
    reduced.addEventListener("change", stop);

    // Keep the two ends of the flight in the same coordinate system even when
    // the source was in the previous view. Only the Commit Bird and gold trace move.
    function fly(from: DOMRect, to: HTMLElement, typing: boolean) {
        const box = demo.getBoundingClientRect(),
            target = to.getBoundingClientRect();
        const x = from.x + from.width / 2 - box.left,
            y = from.y + from.height / 2 - box.top;
        const endX = target.x + 28 - box.left,
            endY = target.y + target.height / 2 - box.top;
        const dx = endX - x,
            distance = Math.hypot(dx, endY - y);
        const rise = Math.min(110, distance * 0.4);
        const bend = Math.min(
            box.width - 24,
            Math.max(24, x + dx * 0.32 + (Math.abs(dx) < 90 ? 90 : 0)),
        );
        const path = `M${x} ${y} C${bend} ${Math.max(24, y - rise)} ${x + dx * 0.83} ${Math.max(24, endY - rise * 0.72)} ${endX} ${endY}`;
        const trail = get<SVGPathElement>(".cd-trail path");
        const commitBird = get(".cd-flight");
        trail.setAttribute("d", path);
        commitBird.style.offsetPath = `path("${path}")`;
        const duration = Math.min(1160, 660 + distance * 0.85);
        const timing = { duration, easing: "cubic-bezier(.28,.08,.21,1)" };
        const sign = dx < 0 ? -1 : 1;
        animations.push(
            commitBird.animate(
                [
                    {
                        offsetDistance: "0%",
                        transform: `scale(${sign * 0.7},.7) rotate(-15deg)`,
                        opacity: 0,
                    },
                    { opacity: 1, offset: 0.14 },
                    { transform: `scale(${sign * 1.18},1.18) rotate(3deg)`, offset: 0.48 },
                    { opacity: 1, offset: 0.8 },
                    {
                        offsetDistance: "100%",
                        transform: `scale(${sign * 0.68},.68) rotate(20deg)`,
                        opacity: 0,
                    },
                ],
                timing,
            ),
            trail.animate(
                [
                    { strokeDashoffset: 1, opacity: 0 },
                    { opacity: 0.88, offset: 0.24 },
                    { strokeDashoffset: -1, opacity: 0 },
                ],
                timing,
            ),
        );
        if (typing) {
            animations.push(
                to.querySelector("code")!.animate(
                    { clipPath: ["inset(0 100% 0 0)", "inset(0)"] },
                    {
                        delay: duration * 0.47,
                        duration: 800,
                        easing: "steps(28,end)",
                        fill: "backwards",
                    },
                ),
            );
        }
    }

    function render() {
        const isStudio = step === "local" || step === "ticket";
        studio.hidden = !isStudio;
        pull.hidden = step !== "draft" && step !== "opened";
        review.hidden = isStudio || !pull.hidden;
        for (const button of starts)
            button.setAttribute("aria-pressed", String(button.dataset.source === start));
        for (const button of tools)
            button.setAttribute("aria-pressed", String(button.dataset.tool === author));
        for (const item of roles) item.hidden = item.dataset.by !== author;
        for (const item of screens) item.hidden = !item.dataset.steps!.split(" ").includes(step);
        if (!pull.hidden) return pull;
        const current = isStudio ? studio : review;
        const fixed = !isStudio && step !== "finding";
        const line = (test: string) => `if (fails ${test}) alertOps()`;
        current.querySelector("[data-old]")!.textContent = line(fixed ? ">= 3" : "> 5");
        current.querySelector("[data-new]")!.textContent = line(
            step === "local" || fixed ? "=== 3" : ">= 3",
        );
        return current;
    }

    // Enter directly from the fictional checkout card without changing the default for other visitors.
    document.querySelector("[data-open-ticket]")?.addEventListener("click", () => {
        stop();
        start = step = "ticket";
        render();
    });

    demo.addEventListener("click", (event) => {
        const button = event.target instanceof Element && event.target.closest("button");
        if (!button) return;
        const { action, source, tool } = button.dataset;
        const previous = !pull.hidden ? pull : studio.hidden ? review : studio;
        const origin =
            previous === pull
                ? button
                : action === "replay"
                  ? get("[data-source][aria-pressed=true]")
                  : action === "next" && step === "finding"
                    ? get(".cd-reader .cd-person")
                    : action === "next" || action === "swap"
                      ? get(".cd-writer .cd-person")
                      : button;
        const from = origin.getBoundingClientRect();
        if (source === "local" || source === "ticket") {
            if (step === source) return;
            start = step = source;
        } else if (tool) {
            if (author === tool) return;
            author = tool;
        } else if (action === "review") {
            step = "finding";
        } else if (action === "return") {
            step = "passed";
        } else if (action === "back") {
            step = start;
        } else if (action === "swap") {
            author = author === "claude" ? "codex" : "claude";
            step = "finding";
        } else if (action === "next" && step !== "local" && step !== "ticket") {
            step = step === "opened" ? start : afterReview[step];
        } else if (action !== "replay") return;

        stop();
        const current = render();
        const isStudio = current === studio;
        const message =
            current === pull
                ? [get(".pr-meta").innerText, get(".pr-status").innerText]
                : isStudio
                  ? [get(".cd-branch").innerText, get(".cd-shell .cd-result").innerText]
                  : [
                        get(".cd-task").innerText,
                        get(".cd-reader .cd-person").innerText,
                        get(".cd-feedback").innerText,
                    ];
        status.textContent = message.join(". ");
        if (current !== previous) {
            const primary = current.querySelector<HTMLButtonElement>(".cd-go")!;
            primary.focus({ preventScroll: true });
            const visible = demo.offsetHeight <= window.innerHeight ? demo : primary;
            visible.scrollIntoView({ block: "nearest", behavior: "instant" });
        }
        if (
            !reduced.matches &&
            (event.detail || action === "replay") &&
            CSS.supports("offset-path", 'path("M0 0L1 1")')
        ) {
            if (current === pull || previous === pull) {
                const target = current === pull ? get(".pr-meta strong:not([hidden])") : current;
                animations.push(
                    target.animate(
                        { opacity: [0.45, 1], transform: ["translateY(6px)", "translateY(0)"] },
                        { duration: 300, easing: "ease-out" },
                    ),
                );
                return;
            }
            const typing = isStudio || step === "fixed";
            const target = current.querySelector<HTMLElement>(
                typing ? ".cd-plus" : ".cd-feedback",
            )!;
            fly(from, target, typing);
        }
    });
    render();
    demo.disabled = false;
}

const section = document.getElementById("code");
if (section) initCodeDemo(section);
