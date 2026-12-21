import path from "node:path";
import { defineConfig, type Plugin } from "vite";
import tailwindcss from "@tailwindcss/vite";
import type { RenderedPage } from "./src/entry-server";

const SERVER_ENTRY = "/src/entry-server.tsx";

/*
 * The dev half of the prerender. It fills the two markers scripts/prerender.mjs
 * fills after a build, so the dev page is the static page rather than an
 * approximation of it. The two halves share nothing but the markers and
 * entry-server's `render`, so a change to either is checked in a built page too.
 */
function prerenderInDev(): Plugin {
    return {
        name: "site:prerender-dev",
        apply: "serve",
        transformIndexHtml: {
            order: "pre",
            async handler(html, ctx) {
                // `vite preview` also runs as "serve", with no dev server.
                if (!ctx.server) return html;
                const entry = (await ctx.server.ssrLoadModule(SERVER_ENTRY)) as {
                    render: () => RenderedPage;
                };
                const page = entry.render();
                return html
                    .replace("<!--site-head-->", () => page.head)
                    .replace("<!--site-html-->", () => page.html);
            },
        },
        // The components are never in the browser's module graph, so the client
        // would not hear about an edit to one.
        handleHotUpdate({ server }) {
            server.ws.send({ type: "full-reload" });
        },
    };
}

export default defineConfig(({ command }) => ({
    plugins: [tailwindcss(), prerenderInDev()],
    resolve: {
        alias: {
            "@": path.resolve(import.meta.dirname, "./src"),
        },
    },
    server: {
        port: 5180,
        strictPort: true,
        // The overlay's Markdown renderer is read from the app's sources, one
        // folder up (src/lib/markdown.ts).
        fs: { allow: [".."] },
    },
    preview: {
        port: 5181,
        strictPort: true,
    },
    ssr: {
        // The server bundle is imported by a plain Node script from dist/, so the
        // build inlines everything. Bundling React's CommonJS in dev would break it.
        noExternal: command === "build" ? true : [],
    },
}));
