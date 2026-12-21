import { lines } from "./GoldEngraving";

export function CodeArt({ pair = false }: { pair?: boolean }) {
    if (pair)
        return (
            <svg
                className="cd-art"
                viewBox="0 0 760 620"
                preserveAspectRatio="none"
                aria-hidden="true"
            >
                <linearGradient id="cd-filament">
                    <stop stopColor="#ad6221" />
                    <stop offset=".1" stopColor="#ffedbd" />
                    <stop offset=".3" stopColor="#ba702b" />
                    <stop offset=".5" stopColor="#f7c580" />
                    <stop offset=".7" stopColor="#8d5229" />
                    <stop offset=".9" stopColor="#ffefbc" />
                    <stop offset="1" stopColor="#be7d3b" />
                </linearGradient>
                <g stroke="url(#cd-filament)" fill="none" strokeWidth=".85">
                    {lines(65, (t) => [
                        -40,
                        115 + 433 * t,
                        110,
                        518 - t * 365,
                        229,
                        175 + 389 * t,
                        380,
                        353,
                        640,
                        520 - t * 368,
                        810,
                        140 + 407 * t,
                    ])}
                </g>
            </svg>
        );
    return (
        <svg className="cd-art" viewBox="0 0 760 620" preserveAspectRatio="none" aria-hidden="true">
            <linearGradient id="cd-brass" x1=".13" y1=".5" x2=".94" y2=".83">
                <stop stopColor="#46241d" />
                <stop offset=".19" stopColor="#efaf53" />
                <stop offset=".27" stopColor="#ffe6ab" />
                <stop offset=".52" stopColor="#734029" />
                <stop offset=".74" stopColor="#c17b3a" />
                <stop offset=".9" stopColor="#fff2b4" />
                <stop offset="1" stopColor="#c88735" />
            </linearGradient>
            <path
                d="M-40 451C111 744 381 547 534 518S756 460 801 282V729H-50Z"
                fill="url(#cd-brass)"
                opacity=".58"
            />
            <g stroke="#70371a" fill="none" strokeWidth=".7">
                {lines(72, (t) => [
                    -50,
                    378 + t * 174,
                    208,
                    875 - t * 232,
                    230,
                    396 + t * 350,
                    501,
                    505 + 185 * t,
                    754,
                    215 + t * 245,
                    864,
                    96,
                ])}
            </g>
        </svg>
    );
}

// Local illustrations distinguish the two terminal tabs without fetching provider assets.
export function ToolMark({ tool }: { tool: "claude" | "codex" }) {
    return (
        <svg className="cd-mark" aria-hidden="true" viewBox="0 0 32 32">
            {tool === "claude" ? (
                <path
                    d="m2 15 28 2M15 30 17 2M3.5 22 28 10M23 28 9 4M8 27 24 5M27.5 24 4.5 8"
                    fill="none"
                    stroke="#f59365"
                    strokeWidth="3.25"
                    strokeLinecap="round"
                />
            ) : (
                <>
                    <rect width="28" height="28" x="2" y="2" rx="8" fill="#81d0ff" />
                    <path
                        d="M8 10l6 6-6 6m9 0h7"
                        stroke="#0d2239"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        strokeWidth="2.8"
                        fill="none"
                    />
                </>
            )}
        </svg>
    );
}
