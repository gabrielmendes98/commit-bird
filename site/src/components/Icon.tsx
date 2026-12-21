/*
 * The few line icons the drawn call window needs. Drawn here, in code: the page
 * loads no icon set (README.md › No outside requests).
 */
const PATHS = {
    download: <path d="M12 3v12m-5-5 5 5 5-5M3 15v4q0 2 2 2h14q2 0 2-2v-4" />,
    branch: (
        <>
            <circle cx="6" cy="18" r="3" />
            <circle cx="18" cy="6" r="3" />
            <path d="M6 15V3m12 6q0 6-9 9" />
        </>
    ),
    code: <path d="m7 6-5 6 5 6m10-12 5 6-5 6M14 4l-4 16" />,
    swap: <path d="M3 7h17l-4-4m4 14H3l4 4" />,
    prompt: <path d="m7 5 7 7-7 7" />,
    alert: (
        <>
            <circle cx="12" cy="12" r="9" />
            <path d="M12 7v6m0 4v.1" />
        </>
    ),
    organization: (
        <>
            <rect x="8" y="3" width="8" height="6" rx="1.5" />
            <rect x="1.5" y="15" width="8" height="6" rx="1.5" />
            <rect x="14.5" y="15" width="8" height="6" rx="1.5" />
            <path d="M12 9v3M5.5 15v-3h13v3" />
        </>
    ),
    board: (
        <>
            <rect x="3" y="3" width="18" height="18" rx="3" />
            <path d="M8 7v7m4-7v10m4-10v4" />
        </>
    ),
    folder: (
        <path d="M2 18V6a2 2 0 0 1 2-2h5l3 3h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2Z" />
    ),
    ticket: (
        <>
            <circle cx="12" cy="12" r="9" />
            <circle cx="12" cy="12" r="2.5" fill="currentColor" stroke="none" />
        </>
    ),
    plus: <path d="M12 4v16M4 12h16" />,
    check: <path d="m4 12 5 5L20 6" />,
    waveform: <path d="M3 10v4m4.5-7v10M12 3v18m4.5-14v10m4.5-7v4" />,
    workspace: (
        <>
            <rect x="2.5" y="4" width="19" height="16" rx="3" />
            <path d="M9 4v16m-6-11h6" />
        </>
    ),
    document: (
        <path d="M5 4a2 2 0 0 1 2-2h7l5 5v13a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2ZM14 3v5h5M9 12h6m-6 4h4" />
    ),
    tasks: <path d="m3 6 2 2 4-4m3 3h9M3 13l2 2 4-4m3 3h9m-9 6h9" />,
    email: (
        <>
            <rect x="2" y="5" width="20" height="14" rx="3" />
            <path d="m3 7 9 6 9-6" />
        </>
    ),
    zoom: (
        <>
            <circle cx="10" cy="10" r="6.8" />
            <path d="m15 15 6 6m-14-11h6" />
            <path d="M10 7v6" />
        </>
    ),
    saved: (
        <>
            <rect x="3" y="3" width="18" height="18" rx="4" />
            <path d="m7.5 12 3 3 6-6" />
        </>
    ),
    replay: <path d="M3 4v6h6M4 10a8.5 8.5 0 1 1 1.8 8" />,

    mic: (
        <>
            <rect x="9" y="3" width="6" height="11" rx="3" />
            <path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21" />
        </>
    ),
    "mic-off": (
        <>
            <rect x="9" y="3" width="6" height="11" rx="3" />
            <path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21M4 4l16 16" />
        </>
    ),
    camera: (
        <>
            <rect x="3" y="6.5" width="12" height="11" rx="2.5" />
            <path d="M15 10.5l6-3v9l-6-3z" />
        </>
    ),
    screen: (
        <>
            <rect x="3" y="4.5" width="18" height="12.5" rx="2" />
            <path d="M8.5 20.5h7M12 13.5v-5M9.5 10.5L12 8l2.5 2.5" />
        </>
    ),
    captions: (
        <>
            <rect x="3" y="5.5" width="18" height="13" rx="2.5" />
            <path d="M7 11h4M13 11h4M7 14.5h7" />
        </>
    ),
    pc: (
        <>
            <rect x="3" y="4.5" width="18" height="12.5" rx="2" />
            <path d="M8.5 20.5h7M12 17v3.5" />
        </>
    ),
    cloud: (
        <path d="M7 18.5a4.5 4.5 0 0 1-.6-8.96 5.5 5.5 0 0 1 10.74 1.2A3.9 3.9 0 0 1 16.6 18.5z" />
    ),
    out: <path d="M4.5 12h14M13 6.5l5.5 5.5-5.5 5.5" />,
    back: <path d="M19.5 12h-14M11 6.5L5.5 12l5.5 5.5" />,
    down: <path d="M12 4.5v14M6.5 13l5.5 5.5 5.5-5.5" />,
    "win-min": <path d="M5 12h14" />,
    "win-max": <rect x="5.5" y="5.5" width="13" height="13" rx="1.5" />,
    "win-close": <path d="M6 6l12 12M18 6L6 18" />,
    leave: (
        <path d="M3.5 14.6c5-4.6 12-4.6 17 0l-2.2 2.6-3.3-1.6v-2.3a9 9 0 0 0-6 0v2.3l-3.3 1.6z" />
    ),
} as const;

export type IconName = keyof typeof PATHS;

export function Icon({ name }: { name: IconName }) {
    return (
        <svg
            className="icon"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
            strokeLinejoin="round"
            aria-hidden="true"
        >
            {PATHS[name]}
        </svg>
    );
}
