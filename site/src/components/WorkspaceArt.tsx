import { lines } from "./GoldEngraving";
import { CommitBird } from "./CommitBird";

export function WorkspaceArt() {
    return (
        <svg
            className="ws-ribbon"
            viewBox="0 0 760 550"
            preserveAspectRatio="none"
            aria-hidden="true"
        >
            <linearGradient id="ws-metal" x1="0" x2=".91" y1="0" y2="1">
                <stop stopColor="#825136" />
                <stop offset=".27" stopColor="#f2c175" />
                <stop offset=".39" stopColor="#fff1bc" />
                <stop offset=".56" stopColor="#b97537" />
                <stop offset=".73" stopColor="#563125" />
                <stop offset=".89" stopColor="#c69150" />
                <stop offset="1" stopColor="#ffe6ac" />
            </linearGradient>
            <linearGradient id="ws-wire">
                <stop stopColor="#834727" />
                <stop offset=".32" stopColor="#f7bc73" />
                <stop offset=".62" stopColor="#ffc26d" />
                <stop offset=".86" stopColor="#fff1bb" />
                <stop offset="1" stopColor="#c18541" />
            </linearGradient>
            <path fill="url(#ws-metal)" d="M100 580C442 402 662 543 810 -60V590Z" />
            <path fill="url(#ws-metal)" opacity=".8" d="M284 568C500 464 624 552 780 245V580Z" />
            <g fill="none" stroke="url(#ws-wire)" strokeWidth=".8">
                {lines(72, (t) => [
                    -31,
                    538 + t * 201,
                    308,
                    413 + t * 209,
                    720,
                    493 + t * 108,
                    813,
                    -180 + 620 * t,
                ])}
            </g>
        </svg>
    );
}

/** Both fans use the same engraving. Each pivots at its own edge of the Commit Bird seal. */
export function WorkspaceWings() {
    return (
        <div className="ws-wings" aria-hidden="true">
            <svg viewBox="0 0 760 232" fill="none">
                <defs>
                    <g id="ws-feathers" stroke="url(#ws-wire)" strokeWidth="1.5">
                        {lines(30, (t) => [
                            380,
                            100,
                            245 + 64 * t,
                            30 + 243 * t,
                            135 - 23 * t,
                            225 - 135 * t,
                            0,
                            30,
                        ])}
                    </g>
                </defs>
                <g className="ws-wing">
                    <use href="#ws-feathers" />
                </g>
                <g transform="translate(760 0) scale(-1 1)">
                    <g className="ws-wing">
                        <use href="#ws-feathers" />
                    </g>
                </g>
            </svg>
            <span>
                <CommitBird />
            </span>
        </div>
    );
}
