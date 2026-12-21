/*
 * Fails the build when the page says something the app does not.
 * See README.md › Facts come from the Rust source.
 *
 * - src/content/shortcuts.json must match SETTING_DEFAULTS in
 *   ../rust/crates/core/src/settings.rs for every shortcut it lists.
 * - src/content/modes.json must match BUILT_IN_MODES in
 *   ../rust/crates/core/src/modes.rs: same names, groups and order.
 * - the button and the audio sources some sentences rely on must be in the app.
 * - the Windows commands in src/content/build.json must be the "Build and run" block
 *   of ../rust/README.md, and the Mac ones the end of a block in ../README.md.
 * - the Mac app (../src) must have the same default shortcuts and modes, and what the
 *   sentences about both systems rely on.
 * - the card, provider, label and placeholder in src/content/key-field.json must be those of
 *   the agent key field in ../rust/crates/app/src/ui/settings/.
 */
import { readFile } from "node:fs/promises";
import path from "node:path";

const site = path.resolve(import.meta.dirname, "..");
const rust = path.resolve(site, "../rust/crates/core/src");

const read = (file) => readFile(file, "utf8");
const json = async (file) => JSON.parse(await read(path.join(site, "src/content", file)));

/** The text of a Rust string literal's body, with its escapes resolved. */
function unescape(body) {
    return body.replace(/\\(.)/g, (_, char) => (char === "n" ? "\n" : char));
}

/** The body of `pub const NAME: … = &[ … ];`. */
function constBody(source, name, file) {
    const start = source.indexOf(`pub const ${name}:`);
    const end = start < 0 ? -1 : source.indexOf("\n];", start);
    if (start < 0 || end < 0) throw new Error(`${file}: cannot find ${name}.`);
    return source.slice(start, end);
}

const problems = [];

// ---------------------------------------------------------------- shortcuts
const settingsBody = constBody(
    await read(path.join(rust, "settings.rs")),
    "SETTING_DEFAULTS",
    "settings.rs",
);
const defaults = new Map();
for (const [, key, value] of settingsBody.matchAll(
    /\(\s*"([A-Z_]+)",\s*"((?:[^"\\]|\\.)*)"\s*\)/g,
)) {
    defaults.set(key, unescape(value));
}
const shortcuts = await json("shortcuts.json");
for (const [key, value] of Object.entries(shortcuts)) {
    if (!defaults.has(key)) problems.push(`shortcuts.json: ${key} is not a setting of the app.`);
    else if (defaults.get(key) !== value) {
        problems.push(
            `shortcuts.json: ${key} is "${value}", but the app's default is "${defaults.get(key)}".`,
        );
    }
}

// -------------------------------------------------------------------- modes
const modesBody = constBody(await read(path.join(rust, "modes.rs")), "BUILT_IN_MODES", "modes.rs");
const builtIn = [];
for (const [, block] of modesBody.matchAll(/BuiltInMode\s*\{([\s\S]*?)\n    \},/g)) {
    const title = /title:\s*"((?:[^"\\]|\\.)*)"/.exec(block);
    const group = /group:\s*(?:Some\("((?:[^"\\]|\\.)*)"\)|None)/.exec(block);
    if (!title || !group) throw new Error("modes.rs: a built-in mode has no title or group.");
    builtIn.push({
        title: unescape(title[1]),
        group: group[1] === undefined ? null : unescape(group[1]),
    });
}
if (builtIn.length === 0) throw new Error("modes.rs: found no built-in modes.");
const modes = await json("modes.json");
const show = (list) =>
    list.map((mode) => `${mode.title}${mode.group ? ` (${mode.group})` : ""}`).join(", ");
if (show(modes) !== show(builtIn)) {
    problems.push(
        `modes.json differs from the app's built-in modes.\n    page: ${show(modes)}\n    app:  ${show(builtIn)}`,
    );
}

// ------------------------------------------------ what the sentences rely on
// "Copy one as Markdown" and "what your PC plays, your microphone, or both"
// (src/lib/i18n.ts) need these in the app.
const ui = path.resolve(site, "../rust/crates/app/src/ui");
const meetings = await read(path.join(ui, "home/meetings.rs"));
const form = await read(path.join(ui, "settings/form.rs"));
const relied = [
    [
        "a Copy Markdown button",
        /kit::icon_button\(\s*"[^"]*",\s*icons::COPY,\s*"Copy Markdown"/.test(meetings),
    ],
    ["the audio source of the PC", form.includes('Opt::new("system",')],
    ["the audio source of the microphone", form.includes('Opt::new("microphone",')],
    ["the audio source of both", form.includes('Opt::new("both",')],
];
for (const [what, found] of relied) {
    if (!found)
        problems.push(`i18n.ts: a sentence relies on ${what}, which the app does not have.`);
}

// ------------------------------------------------------------- the Mac app
// The Electron app in ../src is the one the page offers on macOS. What the page says
// of both systems has to hold there too.
const mac = path.resolve(site, "../src");
const macSettings = await read(path.join(mac, "settings-config.ts"));
const macDefaults = new Map(
    [...macSettings.matchAll(/\b([A-Z_]*HOTKEY): "((?:[^"\\]|\\.)*)"/g)]
        .reverse()
        .map(([, key, value]) => [key, unescape(value)]),
);
for (const [key, value] of Object.entries(shortcuts)) {
    if (macDefaults.get(key) !== value) {
        problems.push(
            `shortcuts.json: ${key} is "${value}", but the Mac app's default is "${macDefaults.get(key)}".`,
        );
    }
}
const macModes = [
    ...(await read(path.join(mac, "meeting-modes.ts"))).matchAll(
        /^ {4}id: "[^"]+", title: "([^"]+)"/gm,
    ),
].map((m) => m[1]);
if (macModes.join() !== modes.map((mode) => mode.title).join()) {
    problems.push(`modes.json differs from the Mac app's built-in modes: ${macModes.join(", ")}`);
}
const macPage = await read(path.join(mac, "application/index.html"));
const macContext = await read(path.join(mac, "context-extraction.ts"));
const macReadme = (await read(path.resolve(site, "../README.md"))).replace(/\r\n/g, "\n");
const macRelied = [
    ["a Copy Markdown button", macPage.includes(">Copy Markdown</button>")],
    [
        "the three audio sources",
        /<select name="AUDIO_SOURCE"><option value="system">.*value="microphone".*value="both"/.test(
            macPage,
        ),
    ],
    [
        "OpenAI and Cursor, and no other provider",
        /<select name="AGENT_PROVIDER"><option value="openai">OpenAI<\/option><option value="cursor">Cursor<\/option><\/select>/.test(
            macPage,
        ),
    ],
    [
        "keys encrypted before they are saved",
        (await read(path.join(mac, "settings.ts"))).includes("safeStorage.encryptString(value)"),
    ],
    [
        "PowerPoint, PDF, Word and text files",
        ["pdf", "docx", "pptx", "txt"].every((type) => macContext.includes(`"${type}"`)),
    ],
    ["macOS 13 or later", macReadme.includes("- macOS 13+")],
];
for (const [what, found] of macRelied) {
    if (!found)
        problems.push(`the Mac app: a sentence relies on ${what}, which its code does not show.`);
}

// ---------------------------------------------------------- build commands
const readme = (await read(path.resolve(site, "../rust/README.md"))).replace(/\r\n/g, "\n");
const build = await json("build.json");
if (!macReadme.includes("\n" + build.mac.join("\n") + "\n```")) {
    problems.push(
        `build.json: README.md has no command block that ends with "${build.mac.join(" ; ")}".`,
    );
}
if (!readme.includes("```powershell\n" + build.windows.join("\n") + "\n```")) {
    problems.push(
        `build.json: rust/README.md has no command block that reads "${build.windows.join(" ; ")}".`,
    );
}

// --------------------------------------------------------------- key field
const settings = await read(path.join(ui, "settings/mod.rs"));
const agent = await read(path.join(ui, "settings/agent.rs"));
const keyField = await json("key-field.json");
if (!agent.includes(`key_field(&f.agent_key, "${keyField.label}",`)) {
    problems.push(
        `key-field.json: the agent key field of the app is not labelled "${keyField.label}".`,
    );
}
if (!settings.includes(`Self::Agent => ("agent", "${keyField.card}",`)) {
    problems.push(`key-field.json: no card of the app's Settings is called "${keyField.card}".`);
}
if (
    !agent.includes(`kit::select(&f.provider).label("${keyField.provider.label}")`) ||
    !form.includes(
        `provider: fields::new_select(vec![Opt::new("openai", "${keyField.provider.value}")`,
    )
) {
    problems.push(
        `key-field.json: the app has no "${keyField.provider.label}" that offers "${keyField.provider.value}".`,
    );
}
const prompt =
    /fn key_prompt\(saved: bool\)[^{]*\{\s*if saved\s*\{\s*""\s*\}\s*else\s*\{\s*"([^"]+)"/.exec(
        form,
    );
if (
    !form.includes('agent_key: fields::new_input("", key_prompt(state.has_agent_key)') ||
    prompt?.[1] !== keyField.placeholder
) {
    problems.push(
        `key-field.json: the agent key field of the app does not say "${keyField.placeholder}".`,
    );
}

if (problems.length > 0) {
    console.error(`check-facts: the page disagrees with the app.\n  ${problems.join("\n  ")}`);
    process.exit(1);
}
console.log(
    `check-facts: ${Object.keys(shortcuts).length} shortcuts, ${modes.length} modes, ${relied.length} things the sentences rely on, ${build.windows.length + build.mac.length} build commands and the key field match the Windows app; the shortcuts, the modes and ${macRelied.length} things match the Mac app`,
);
