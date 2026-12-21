// Interpolate between two contours at build time. Reversing their order at
// successive crests makes the lines fold through one another like a ribbon.
const threads = 36;
// Start mid-cycle so the strands are already moving at different phases on first paint.
const threadDelayMs = 52;

function contour(i: number) {
    const t = i / threads;
    const at = (start: number, end: number) => Math.round(start + (end - start) * t);
    const fold = Math.round(Math.sin(t * Math.PI) * 80);
    return [
        `M0 154 C155 123 202 ${at(258, 83)} ${at(395, 330) + fold} ${at(124, 168)}`,
        `S${at(555, 545) + fold} ${at(8, 206)} ${at(681, 626)} ${at(83, 92)}`,
        `S${at(851, 822)} ${at(200, -10) + fold} 1030 ${at(36, 143)}`,
    ].join(" ");
}

/** The closing illustration reuses the same engraving as the headline. */
export function SoundWave({ repeat = false }: { repeat?: boolean }) {
    return (
        <svg
            className="sound-wave"
            aria-hidden="true"
            focusable="false"
            viewBox="0 0 1030 240"
            preserveAspectRatio="none"
            fill="none"
        >
            {repeat ? (
                <use href="#gold-wave" />
            ) : (
                <>
                    <defs>
                        <linearGradient id="gold-thread">
                            <stop stopColor="#d49240" stopOpacity="0" />
                            <stop offset=".2" stopColor="#d99642" stopOpacity=".5" />
                            <stop offset=".32" stopColor="#ffdda2" />
                            <stop offset=".44" stopColor="#bd782b" stopOpacity=".55" />
                            <stop offset=".57" stopColor="#ffe6ae" />
                            <stop offset=".74" stopColor="#bc7525" stopOpacity=".6" />
                            <stop offset=".88" stopColor="#ffe6ae" />
                            <stop offset="1" stopColor="#d69332" stopOpacity="0" />
                        </linearGradient>
                    </defs>
                    <g id="gold-wave" stroke="url(#gold-thread)" strokeWidth="1">
                        {Array.from({ length: threads + 1 }, (_, i) => (
                            <path
                                key={i}
                                d={contour(i)}
                                style={{ animationDelay: `${(i - threads) * threadDelayMs}ms` }}
                                opacity={i === 0 || i === threads ? 1 : 0.7}
                            />
                        ))}
                    </g>
                </>
            )}
        </svg>
    );
}
