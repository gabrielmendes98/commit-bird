// No app or network access. Each scene is a seven-second illustration.
// Hold the final, server-rendered frame until the scene is in view.
const duration = 7000;
const press = 1450;
const flight = 720;
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const clamp = (n: number) => Math.max(0, Math.min(n, 1));
const mix = (a: number, b: number, t: number) => a + (b - a) * t;
function progress(ms: number, start: number, length: number) {
    const t = clamp((ms - start) / length);
    return t * t * (3 - 2 * t);
}
const px = (n: number) => n.toFixed(2) + "px";

function player(root: HTMLElement) {
    const find = <T extends Element = HTMLElement>(selector: string) =>
        root.querySelector<T>(selector)!;
    const film = find(".film");
    const thread = root.dataset.scene === "thread";
    const briefing = root.dataset.scene === "briefing";
    const shortcut = find<HTMLButtonElement>(".shortcut");
    const keys = shortcut.querySelectorAll("kbd");
    const answer = find(".answer");
    const perch = find(".perch");
    const bird = perch.querySelector("svg")!;
    const near = find<SVGPathElement>(".commit-bird-near");
    const far = find<SVGPathElement>(".commit-bird-far");
    const voice = root.querySelectorAll<HTMLElement>(".sound i");
    const speaker = root.querySelector<HTMLElement>(".portrait");
    const paper = root.querySelector<HTMLElement>(".paper");
    const waiting = root.querySelector<HTMLElement>(".listenstate");
    const caption = root.querySelector<HTMLElement>(".caption");
    const deck = root.querySelector<HTMLElement>(".deckcopy");
    const shade = root.querySelector<HTMLElement>(".shade");
    const note = root.querySelector<HTMLElement>(".decknote");
    const controls = root.querySelector<HTMLElement>(".transport");
    const play = root.querySelector<HTMLButtonElement>(".play");
    const seek = root.querySelector<HTMLInputElement>(".seek");
    const elapsed = root.querySelector<HTMLElement>(".elapsed");
    let ms = duration;
    let frame = 0;
    let previous = 0;
    let seen = false;
    let path: { dx: number; dy: number; bend: number; lift: number; shift: number };

    // Measure in the scene's own coordinate space, even inside a scaled preview.
    function measure() {
        const bounds = film.getBoundingClientRect();
        if (!bounds.width) return;
        const scale = film.clientWidth / bounds.width;
        const key = shortcut.getBoundingClientRect();
        const target = perch.getBoundingClientRect();
        const x = (key.left - bounds.left + key.width * (thread ? 0.07 : 0.86)) * scale;
        const y = (key.top - bounds.top + key.height * (thread ? 0.63 : 0.15)) * scale;
        const side = target.width * scale;
        const left = (target.left - bounds.left) * scale;
        const top = (target.top - bounds.top) * scale;
        const width = film.clientWidth;
        path = {
            dx: x - left - side / 2,
            dy: y - top - side / 2,
            bend: thread
                ? -Math.min(width * 0.18, x - side * 0.73)
                : briefing
                  ? width * 0.07
                  : -width * 0.026,
            lift: Math.min(73, width * (thread ? 0.03 : 0.102)),
            shift: answer.offsetHeight + (caption ? answer.offsetTop - caption.offsetHeight : 0),
        };
        // The moving mark lives above the answer while its background fades in.
        if (bird.parentElement !== film) {
            bird.classList.add("bird");
            film.append(bird);
        }
        Object.assign(bird.style, {
            width: px(side),
            height: px(side),
            left: px(left),
            top: px(top),
        });
        paint();
    }

    function bank() {
        const t = 1 - Math.pow(1 - clamp((ms - press - 80) / flight), 1.5);
        const arc = 4 * t * (1 - t);
        const bank = Math.sin(Math.PI * t);
        const sweep = Math.sin(2 * Math.PI * t - 0.3) * bank;
        const x = path.dx * (1 - t) + path.bend * arc;
        const y = path.dy * (1 - t) - path.lift * arc;
        const angle = thread ? 24 * bank : -19 * bank + 16 * Math.sin(2 * Math.PI * t);
        bird.style.opacity = String(progress(ms, press + 60, 120));
        bird.style.transform = `translate(${px(x)},${px(y)}) rotate(${angle}deg) scale(${0.67 + 0.33 * t + 0.26 * bank})`;
        near.style.transform = `rotate(${sweep * 28}deg) scaleY(${1 - bank * 0.23})`;
        far.style.transform = `rotate(${-sweep * 16}deg) scaleY(${1 + sweep * 0.17})`;
    }

    function paint() {
        if (!path) return;
        const focus = progress(ms, press + 60, 670);
        const arrive = progress(ms, press + 570, 380);
        const tap = Math.sin(Math.PI * clamp((ms - press) / 260));
        keys.forEach((key) => {
            key.style.transform = `translateY(${px(tap * 2.4)}) scale(${1 - tap * 0.045})`;
            key.style.borderColor = tap > 0.2 ? "var(--gold)" : "";
        });
        voice.forEach((bar, i) => {
            const amplitude =
                ms === duration
                    ? 1
                    : 0.72 + Math.sin(i * 3 + ms * 0.011) * 0.24 + Math.cos(i + ms * 0.016) * 0.15;
            bar.style.transform = `scaleY(${amplitude})`;
        });
        if (deck && caption && shade && note) {
            deck.style.transform = `translateY(${px((1 - focus) * 22)}) scale(${mix(1.13, 1, focus)})`;
            note.style.opacity = String(1 - progress(ms, press + 60, 220));
            shade.style.opacity = String(0.16 + 0.65 * focus);
            caption.style.transform = `translateY(${px(path.shift * (1 - focus))})`;
        }
        if (paper && waiting) {
            speaker?.style.setProperty(
                "--voice",
                String(1 + (0.5 + 0.5 * Math.sin(ms * 0.016)) * 0.063 * (1 - focus)),
            );
            waiting.style.opacity = String(1 - progress(ms, 1890, 145));
            const saved = progress(ms, 4670, 600);
            paper.style.clipPath = saved === 1 ? "none" : `inset(0 0 ${(1 - saved) * 100}% 0)`;
            bird.style.visibility = saved > 0.2 ? "hidden" : "";
        }
        bank();
        answer.style.opacity = String(arrive);
        if (seek && elapsed) {
            seek.value = String(ms / 1000);
            seek.style.setProperty("--p", (ms / duration) * 100 + "%");
            const time = "0:0" + Math.floor(ms / 1000);
            if (elapsed.textContent !== time) elapsed.textContent = time;
        }
    }
    function label() {
        if (!play) return;
        const { pause, replay, resume, play: start } = play.dataset;
        play.toggleAttribute("data-playing", !!frame);
        find(".action").textContent = (
            frame ? pause : ms === duration ? replay : ms ? resume : start
        )!;
    }
    function pause() {
        cancelAnimationFrame(frame);
        frame = 0;
        label();
    }
    function tick(now: number) {
        ms = Math.min(duration, ms + Math.min(64, Math.max(0, now - previous)));
        previous = now;
        paint();
        if (ms === duration) pause();
        else frame = requestAnimationFrame(tick);
    }
    function run(at: number) {
        if (reduced.matches) return;
        seen = true;
        pause();
        ms = at;
        previous = performance.now();
        paint();
        frame = requestAnimationFrame(tick);
        label();
    }
    function preferences() {
        if (controls) controls.hidden = reduced.matches;
        shortcut.disabled = reduced.matches;
        if (reduced.matches) {
            pause();
            ms = duration;
        }
        measure();
        label();
    }
    play?.addEventListener("click", () => (frame ? pause() : run(ms === duration ? 0 : ms)));
    root.querySelector(".again")?.addEventListener("click", () => run(0));
    shortcut.addEventListener("click", () => run(press));
    seek?.addEventListener("pointerdown", pause);
    seek?.addEventListener("input", () => {
        seen = true;
        pause();
        ms = seek.valueAsNumber * 1000;
        paint();
        label();
    });
    if (reduced.matches) seen = true;
    preferences();
    reduced.addEventListener("change", preferences);
    const resize = new ResizeObserver(measure);
    resize.observe(film);
    resize.observe(answer);
    document.fonts.ready.then(measure);
    const observer = new IntersectionObserver(
        ([entry]) => {
            if (!entry) return;
            if (!seen && entry.intersectionRatio >= 0.55) run(0);
            else if (!entry.isIntersecting && frame) {
                ms = duration;
                pause();
                paint();
            }
        },
        { threshold: [0, 0.55] },
    );
    observer.observe(film);
}

if ("IntersectionObserver" in window && "ResizeObserver" in window) {
    document.querySelectorAll<HTMLElement>("[data-scene]").forEach(player);
}
