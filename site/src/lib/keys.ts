import defaults from "@/content/shortcuts.json";

/** A shortcut the page shows. Its default comes from the app (README.md › Facts). */
export type ShortcutName = keyof typeof defaults;

/*
 * The keys of an accelerator as the Windows app names them, the same rule as
 * `shortcut_label` in rust/crates/app/src/ui/kit.rs:
 * "CommandOrControl+Shift+\" → ["Ctrl", "Shift", "\"].
 */
export function keyParts(accelerator: string): string[] {
    return accelerator
        .split("+")
        .map((part) => part.trim())
        .filter((part) => part.length > 0)
        .map((part) => {
            switch (part.toLowerCase()) {
                case "commandorcontrol":
                case "cmdorctrl":
                case "control":
                case "ctrl":
                    return "Ctrl";
                case "command":
                case "cmd":
                case "super":
                case "meta":
                    return "Win";
                case "option":
                case "alt":
                    return "Alt";
                case "shift":
                    return "Shift";
                case "return":
                    return "Enter";
                default:
                    return part.length === 1
                        ? part.toUpperCase()
                        : part.charAt(0).toUpperCase() + part.slice(1);
            }
        });
}

/** The keys of one of the app's default shortcuts. */
export function shortcutKeys(name: ShortcutName): string[] {
    return keyParts(defaults[name]);
}

/** As the overlay writes a shortcut: "Ctrl+Shift+\". */
export function shortcutLabel(name: ShortcutName): string {
    return shortcutKeys(name).join("+");
}
