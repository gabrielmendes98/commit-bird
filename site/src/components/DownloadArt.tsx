import { lines } from "./GoldEngraving";
import { CommitBird } from "./CommitBird";

// The same etched threads sweep around the tile, then meet under the setup art.
const contours = {
    direct: (t: number) => [
        -20,
        445 + t * 195,
        239,
        322 + 299 * t,
        481,
        623 - 210 * t,
        612,
        325 + 122 * t,
        709,
        97 + 361 * t,
        831,
        -105 + 510 * t,
    ],
    paper: (t: number) => [
        -23,
        216 + 297 * t,
        218,
        724 - 213 * t,
        289,
        346 + 267 * t,
        479,
        460 + 109 * t,
        722,
        396 - 166 * t,
        823,
        255 + 270 * t,
    ],
    guide: (t: number) => [
        -15,
        100 + 210 * t,
        130,
        387 - 248 * t,
        223,
        101 + t * 278,
        368,
        230,
        620,
        386 - 247 * t,
        752,
        102 + t * 204,
    ],
};

export function DownloadThreads({ scene }: { scene: keyof typeof contours }) {
    return (
        <svg
            className="dl-threads"
            viewBox="0 0 736 524"
            preserveAspectRatio="none"
            fill="none"
            aria-hidden="true"
        >
            <linearGradient id={`dl-${scene}`}>
                <stop stopColor="#653528" />
                <stop offset=".22" stopColor="#ffce7a" />
                <stop offset=".37" stopColor="#ffe6b2" />
                <stop offset=".48" stopColor="#b57731" />
                <stop offset=".63" stopColor="#fff7c8" />
                <stop offset=".81" stopColor="#d28835" />
                <stop offset=".95" stopColor="#ffdb8d" />
                <stop offset="1" stopColor="#a9652a" />
            </linearGradient>
            <g stroke={scene === "paper" ? "#8c4b1e" : `url(#dl-${scene})`} strokeWidth=".74">
                {lines(scene === "direct" ? 96 : 68, contours[scene])}
            </g>
        </svg>
    );
}

export function DownloadTile() {
    return (
        <div className="dl-object" aria-hidden="true">
            <div className="dl-tile">
                <CommitBird />
                <span />
            </div>
        </div>
    );
}

export function DownloadsFolder() {
    return (
        <svg className="dl-folder" viewBox="0 0 232 181" aria-hidden="true">
            <linearGradient id="dl-gold" x2=".68" y2="1">
                <stop stopColor="#fff3c6" />
                <stop offset=".46" stopColor="#f7c879" />
                <stop offset="1" stopColor="#c68132" />
            </linearGradient>
            <linearGradient id="dl-page" x2=".9" y2="1">
                <stop stopColor="#fffdf0" />
                <stop offset=".59" stopColor="#fff2d6" />
                <stop offset="1" stopColor="#ceb183" />
            </linearGradient>
            <linearGradient id="dl-tab" x2=".66" y2="1">
                <stop stopColor="#eab363" />
                <stop offset=".5" stopColor="#af672b" />
                <stop offset="1" stopColor="#623317" />
            </linearGradient>
            <g transform="rotate(-6 116 91)">
                <path
                    fill="url(#dl-tab)"
                    stroke="#ffc676"
                    strokeWidth="1.4"
                    d="M18 58Q17 46 28 46h46l14 14h106q12 0 11 12l-9 82q0 10-12 10H40q-10 0-11-10Z"
                />
                <g transform="rotate(13 125 82)">
                    <rect
                        fill="#46251e"
                        opacity=".26"
                        x="70"
                        y="15"
                        width="111"
                        height="139"
                        rx="10"
                    />
                    <path
                        d="M73 19q0-10 10-10h70l29 29v98q0 9-9 9H82q-9 0-9-9Z"
                        fill="url(#dl-page)"
                        stroke="#fff9dd"
                    />
                    <path d="M152 9v21q0 9 9 9h21" fill="#dbc192" stroke="#c9a879" />
                    <rect
                        x="97"
                        y="32"
                        width="55"
                        height="55"
                        rx="13"
                        fill="#291e22"
                        stroke="#e3b454"
                        strokeWidth="1.6"
                    />
                    <g transform="translate(103 38) scale(.052)">
                        <CommitBird />
                    </g>
                </g>
                <path
                    fill="#764021"
                    d="M28 98q0-10 10-10h164q10 0 9 11l-12 59q-1 10-13 10H39q-10 0-10-9Z"
                />
                <path
                    fill="url(#dl-gold)"
                    stroke="#ffe6a7"
                    strokeWidth="1.5"
                    d="M25 98q-1-10 10-10h165q10 0 8 11l-12 58q-1 9-12 9H39q-10 0-10-9Z"
                />
                <path d="M34 90h165q8 0 7 7" fill="none" stroke="#fff1d3" strokeWidth="1.2" />
                <g fill="none" strokeWidth="5" strokeLinejoin="round" strokeLinecap="round">
                    <path d="M115 109v33m-14-14 14 14 14-14" stroke="#fff2bd" />
                    <path d="M115 107v33m-14-14 14 14 14-14" stroke="#9d5a24" />
                </g>
            </g>
        </svg>
    );
}
