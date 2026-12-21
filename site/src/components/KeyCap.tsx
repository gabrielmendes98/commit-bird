import { Fragment } from "react";
import { cn } from "@/lib/cn";
import { shortcutKeys, type ShortcutName } from "@/lib/keys";

/* Arrow keys are drawn as arrows; a screen reader still hears the key's name. */
const GLYPHS: Record<string, string> = { Left: "←", Right: "→", Up: "↑", Down: "↓" };

interface KeyCapProps {
    name: string;
    size?: "sm" | "md" | "lg";
}

/** One key, drawn as a key. */
export function KeyCap({ name, size = "md" }: KeyCapProps) {
    const glyph = GLYPHS[name];
    return (
        <kbd className={cn("key", `key-${size}`)} aria-label={glyph ? name : undefined}>
            {glyph ?? name}
        </kbd>
    );
}

interface KeyComboProps {
    /** One of the app's shortcuts, or the key names themselves. */
    shortcut: ShortcutName | readonly string[];
    size?: "sm" | "md" | "lg";
    className?: string;
}

/** Keys pressed together: Ctrl + Enter. */
export function KeyCombo({ shortcut, size = "md", className }: KeyComboProps) {
    const keys = typeof shortcut === "string" ? shortcutKeys(shortcut) : shortcut;
    return (
        <span className={cn("combo", className)}>
            {keys.map((name, index) => (
                <Fragment key={name}>
                    {index > 0 && (
                        <span className="combo-plus" aria-hidden="true">
                            +
                        </span>
                    )}
                    <KeyCap name={name} size={size} />
                </Fragment>
            ))}
        </span>
    );
}
