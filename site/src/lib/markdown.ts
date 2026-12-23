/*
 * The overlay Markdown renderer, vendored in src/vendor/overlay-markdown.js and
 * run while the page is rendered (README.md › The interactive product tour and
 * meeting timeline). It is a plain script that assigns `module.exports`, so it
 * is evaluated rather than imported: that works the same in the dev server and
 * in the build.
 */
import source from "../vendor/overlay-markdown.js?raw";

type RenderMarkdown = (text: string) => string;

const holder: { exports: unknown } = { exports: {} };
new Function("module", source)(holder);
if (typeof holder.exports !== "function") {
    throw new Error("src/vendor/overlay-markdown.js no longer exports renderMarkdown.");
}

/** Markdown → the HTML the overlay shows. */
export const renderMarkdown = holder.exports as RenderMarkdown;

/*
 * Wraps every word of rendered HTML in a span that carries its position, so CSS
 * can bring the words in one after another (index.css, `.stream`). The text
 * itself is unchanged, and complete without the animation.
 */
export function streamWords(html: string): string {
    let index = 0;
    return html.replace(
        /(<[^>]+>)|([^<]+)/g,
        (_match, tag: string | undefined, text: string | undefined) =>
            tag ??
            (text ?? "").replace(
                /\S+/g,
                (word) => `<span class="w" style="--i:${index++}">${word}</span>`,
            ),
    );
}
