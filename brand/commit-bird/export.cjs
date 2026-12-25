// Raster exports and standalone derivatives of the three SVG masters.
// Run with Node and sharp. No dependency on the desktop or site build.
const fs = require("node:fs");
const path = require("node:path");
const sharp = require("sharp");
const here = file => path.join(__dirname, file);
const read = file => fs.readFileSync(here(file), "utf8").replaceAll("\r\n", "\n").trim();
const check = process.argv[2] === "--check";
if (process.argv.length !== (check ? 3 : 2)) throw Error("Usage: node export.cjs [--check]");
let verified = 0;
function save(file, content) {
    if (!check) return fs.writeFileSync(here(file), content);
    const expected = Buffer.from(content);
    const actual = file.endsWith(".svg")
        ? Buffer.from(fs.readFileSync(here(file), "utf8").replaceAll("\r\n", "\n"))
        : fs.readFileSync(here(file));
    if (!expected.equals(actual)) throw Error("Stale brand export: " + file);
    verified++;
}
const full = read("commit-bird.svg");
const small = read("commit-bird-small.svg");
const lettering = read("wordmark.svg");
// The symbol-only file has the same paths, but no background or third color.
// Refuse it before writing any derivatives, including the Windows icon sets.
function tileColors(source, size) {
    const colors = [...source.matchAll(/fill="(#[A-F0-9]{6})"/g)].map(m => m[1]);
    if (!source.includes(`viewBox="0 0 ${size} ${size}"`) || !source.includes("<rect ") ||
        colors.length !== 3 || new Set(colors).size !== 3) throw Error("Expected a square three-color tile master");
    return colors;
}
const [plum, amber, cream] = tileColors(full, 1068);
if (tileColors(small, 32).join() !== [plum, amber, cream].join()) throw Error("Tile palettes disagree");
const svg = (label, w, h, shapes) =>
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">
  <title>Commit Bird — ${label}</title>
${shapes}
</svg>
`;
function art(source) {
    const start = source.indexOf("  <g");
    if (start < 0 || !source.endsWith("</svg>")) throw Error("Unexpected SVG master structure");
    return source.slice(start, source.lastIndexOf("</svg>")).trimEnd();
}
const wings = art(full);
function mono(source, color) {
    return source.replaceAll(amber, color).replaceAll(cream, color);
}

// Use the wider apertures of the small drawing for the one-ink silhouette.
save("bird.svg", svg("symbol", 832, 818, `  <g transform="translate(-123 -121)">\n${wings}\n  </g>`));
for (const [suffix, color] of [["", plum], ["-light", cream]]) {
    save("bird-mono" + suffix + ".svg", svg("symbol silhouette", 27, 26,
        `  <g transform="translate(-2.75 -2.5)">\n${mono(art(small), color)}\n  </g>`));
    const light = suffix !== "";
    const word = art(lettering).replaceAll(plum, color);
    const bird = light ? wings : mono(wings, color);
    save("lockup" + suffix + ".svg", svg("signature", 1015, 192,
        `  <g transform="translate(-24 -26) scale(.222)">\n${bird}\n  </g>
  <g transform="translate(228 41)">\n${word}\n  </g>`));
}
save("wordmark-light.svg", lettering.replaceAll(plum, cream) + "\n");

// Windows ICO directory with a lossless PNG at every size.
function ico(sizes, pngs) {
    const header = Buffer.alloc(6 + 16 * sizes.length);
    header.writeUInt16LE(1, 2);
    header.writeUInt16LE(sizes.length, 4);
    let offset = header.length;
    sizes.forEach((size, i) => {
        const pos = 6 + i * 16;
        header[pos] = header[pos + 1] = size === 256 ? 0 : size;
        header.writeUInt16LE(1, pos + 4);
        header.writeUInt16LE(32, pos + 6);
        header.writeUInt32LE(pngs[i].length, pos + 8);
        header.writeUInt32LE(offset, pos + 12);
        offset += pngs[i].length;
    });
    return Buffer.concat([header, ...pngs]);
}

async function render(file, source, size) {
    // Supersample vector edges before reducing to the exact display size.
    const png = await sharp(Buffer.from(source), { density: source.includes('viewBox="0 0 32 32"') ? 576 : 144 })
        .resize(size, size).png({ compressionLevel: 9 }).toBuffer();
    save("icons/" + file + ".png", png);
    return png;
}

async function variant(name, background, wing, body) {
    const prefix = name ? name + "/" : "";
    if (!check) fs.mkdirSync(here("icons/" + prefix), { recursive: true });
    const colors = source => source.replaceAll(plum, background).replaceAll(amber, wing).replaceAll(cream, body);
    const master = colors(full), micro = colors(small);
    if (name) {
        save("commit-bird-" + name + ".svg", master + "\n");
        save("commit-bird-" + name + "-small.svg", micro + "\n");
    }
    const sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
    const bitmaps = new Map();
    for (const size of [...sizes, 18, 28, 30, 44, 60, 512, 1024]) {
        bitmaps.set(size, await render(prefix + "commit-bird-" + size, size <= 24 ? micro : master, size));
    }
    save("icons/" + prefix + "commit-bird.ico", ico(sizes, sizes.map(size => bitmaps.get(size))));
    // The 18 px title mark needs the same drawing on both density settings.
    await render(prefix + "commit-bird-18@2x", micro, 36);
    await render(prefix + "commit-bird-16@2x", micro, 32);
    // GPUI applies its own corner mask to the workspace button.
    for (const size of [44, 88]) {
        await render(prefix + "tile-" + size, master.replace(' rx="208"', ""), size);
    }
}

async function main() {
    await variant("", plum, amber, cream);
    await variant("white", "#FFFFFF", "#D46B00", plum);
    await variant("dark", "#414249", "#FFC35A", cream);
    const site = here("../../site/public");
    if (fs.existsSync(site) || fs.existsSync(here("../../site/package.json"))) {
        for (const name of ["lockup-light.svg", "commit-bird.svg", "commit-bird-small.svg"]) {
            save("../../site/public/" + name, read(name) + "\n");
        }
        // The social preview uses the same outlined signature as the site header.
        const signature = await sharp(here("lockup-light.svg"), { density: 144 })
            .resize(820).png().toBuffer();
        const preview = await sharp({ create: { width: 1200, height: 630, channels: 3, background: "#151216" } })
            .composite([{ input: signature, gravity: "center" }])
            .png().toBuffer();
        save("../../site/public/commit-bird.png", preview);
    }
    if (check) console.log(verified + " brand exports match their masters");
}
main().catch(error => { console.error(error); process.exitCode = 1; });
