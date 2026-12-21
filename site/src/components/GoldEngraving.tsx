/** Build the fine lines once, just like the hero waveform. */
export function lines(count: number, path: (t: number) => number[]) {
    return Array.from({ length: count }, (_, i) => {
        const t = i / (count - 1);
        const points = path(t).map(Math.round);
        return (
            <path
                key={i}
                d={`M${points.slice(0, 2).join(" ")} C${points.slice(2, 8).join(" ")}${points.length > 8 ? " S" + points.slice(8).join(" ") : ""}`}
                opacity={(0.36 + 0.63 * Math.sin(t * Math.PI) ** 2).toFixed(2)}
            />
        );
    });
}

export function GoldEngraving({ scene }: { scene: "gallery" | "folds" | "paper" }) {
    const viewBox = { gallery: "0 0 1000 540", folds: "0 0 600 720", paper: "0 0 360 300" };
    return (
        <svg
            className={`engraving ${scene}`}
            viewBox={viewBox[scene]}
            preserveAspectRatio="none"
            fill="none"
            aria-hidden="true"
        >
            {scene === "gallery" && (
                <>
                    <linearGradient id="product-strand" x1="0" x2=".98" y1="0" y2=".09">
                        <stop stopColor="#e8ad5f" />
                        <stop offset=".09" stopColor="#ffdc91" />
                        <stop offset=".21" stopColor="#673618" />
                        <stop offset=".35" stopColor="#ffe2a0" />
                        <stop offset=".56" stopColor="#a86321" />
                        <stop offset=".76" stopColor="#885129" />
                        <stop offset=".93" stopColor="#ffe1a8" />
                        <stop offset="1" stopColor="#be7832" />
                    </linearGradient>
                    <g stroke="url(#product-strand)" strokeWidth=".9">
                        {lines(56, (t) => [
                            -40,
                            197 + 283 * t,
                            200,
                            535 - 226 * t,
                            270,
                            535 - 270 * t,
                            531,
                            241 + 41 * t,
                            830,
                            -90 + 533 * t,
                            1060,
                            335 - 320 * t,
                        ])}
                    </g>
                </>
            )}
            {scene === "folds" && (
                <>
                    <linearGradient id="product-metal" x1=".24" x2=".76" y1="0" y2="1">
                        <stop stopColor="#e8b367" />
                        <stop offset=".12" stopColor="#fff1c3" />
                        <stop offset=".33" stopColor="#e4b97d" />
                        <stop offset=".43" stopColor="#83502c" />
                        <stop offset=".55" stopColor="#422619" />
                        <stop offset=".72" stopColor="#945d2e" />
                        <stop offset=".91" stopColor="#f6cc88" />
                        <stop offset="1" stopColor="#805026" />
                    </linearGradient>
                    <g fill="url(#product-metal)">
                        <path d="M-40 400 Q414 275 657 -95 L633 836H-57Z" />
                        <path d="M-52 710Q240 605 635 5L638 752H-62Z" opacity=".87" />
                        <path d="M-30 725Q424 703 644 354L650 800H-30Z" />
                    </g>
                    <g stroke="#ffe3a1" strokeWidth=".85">
                        {lines(81, (t) => [
                            -80,
                            380 + 410 * t,
                            110,
                            333 + 440 * t,
                            445,
                            198 + 485 * t,
                            671,
                            -136 + 390 * t,
                        ])}
                    </g>
                </>
            )}
            {scene === "paper" && (
                <g stroke="#8d4e13" strokeWidth=".7">
                    {lines(53, (t) => [
                        -21,
                        318,
                        197 + t * 59,
                        350 - t * 101,
                        341 - t * 164,
                        275 - t * 165,
                        410,
                        5 + t * 199,
                    ])}
                </g>
            )}
        </svg>
    );
}
