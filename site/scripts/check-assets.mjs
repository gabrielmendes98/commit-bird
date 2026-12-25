import { readdir, stat } from "node:fs/promises";
import path from "node:path";

// React's server renderer and Vite write double-quoted attributes. Check the
// files in the final output, including lazy images the browser may never load.
export function pageAssets(html) {
    const assets = new Set();
    const origin = "https://commitbird.com";
    for (const [tag, element] of html.matchAll(/<(img|script|link|meta)\b[^>]*>/gi)) {
        const attr = (name) => tag.match(new RegExp("\\s" + name + '="([^"]*)"', "i"))?.[1];
        let source;
        switch (element.toLowerCase()) {
            case "link":
                if (!["icon", "stylesheet", "preload", "modulepreload"].includes(attr("rel")))
                    continue;
                source = attr("href");
                break;
            case "meta":
                if (attr("property") !== "og:image") continue;
                source = attr("content");
                break;
            default:
                source = attr("src");
        }
        if (!source) continue;
        const url = new URL(source, origin);
        if (url.origin === origin) assets.add(decodeURIComponent(url.pathname.slice(1)));
    }
    return assets;
}

export async function checkAssets(html, directory) {
    // Compare exact names on case-insensitive development filesystems too.
    const files = new Set(
        (await readdir(directory, { recursive: true })).map((file) =>
            file.split(path.sep).join("/"),
        ),
    );
    const assets = pageAssets(html);
    for (const file of assets) {
        if (!files.has(file) || file.startsWith(".ssr/"))
            throw new Error("Missing site asset: " + file);
        const info = await stat(path.join(directory, file));
        if (!info.isFile() || !info.size) throw new Error("Empty or invalid site asset: " + file);
    }
    console.log(`check-assets: ${assets.size} local assets verified`);
}
