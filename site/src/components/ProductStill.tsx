import type { ReactNode } from "react";
import { Icon, type IconName } from "./Icon";

const nativeSize = {
    glance: [546, 317],
    live: [940, 620],
    briefing: [1024, 662],
    board: [1024, 662],
    followup: [1024, 662],
    transcript: [1024, 662],
} as const;

export type Capture = keyof typeof nativeSize;
export type Crop = readonly [left: number, top: number, width: number, height: number];

/** Frame a native Windows capture. All crops share the same lazy, local PNG. */
export function ProductStill({ shot, crop, alt }: { shot: Capture; crop?: Crop; alt: string }) {
    const [w, h] = nativeSize[shot];
    const [x, y, width, height] = crop ?? [0, 0, w, h];
    return (
        <span className="product-still" style={{ aspectRatio: `${width} / ${height}` }}>
            <img
                src={`/shots/product-${shot}.png`}
                width={w}
                height={h}
                alt={alt}
                loading="lazy"
                decoding="async"
                style={{
                    width: `${(w / width) * 100}%`,
                    left: `${(-x / width) * 100}%`,
                    top: `${(-y / height) * 100}%`,
                }}
            />
        </span>
    );
}

/** The selected radio exposes its adjacent panel, including with scripts disabled. */
export function ProductChoice({
    group,
    value,
    label,
    icon,
    description,
    initial,
    children,
}: {
    group: string;
    value: string;
    label: string;
    icon?: IconName;
    description?: string;
    initial: boolean;
    children: ReactNode;
}) {
    const id = `${group}-${value}`;
    return (
        <>
            <label className="product-choice">
                <input
                    type="radio"
                    name={group}
                    value={value}
                    defaultChecked={initial}
                    aria-controls={id}
                />
                <span>
                    {icon && <Icon name={icon} />}
                    {label}
                </span>
                {description && <small>{description}</small>}
            </label>
            <div id={id} className="product-view" data-shot={value}>
                {description && <p className="feature-description">{description}</p>}
                {children}
            </div>
        </>
    );
}
