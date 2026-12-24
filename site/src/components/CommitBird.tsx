/** The untiled brand/commit-bird/bird.svg, with separate wing roots for the hero flight. */
export function CommitBird() {
    return (
        <svg
            className="commit-bird"
            viewBox="0 0 832 818"
            width="832"
            height="818"
            aria-hidden="true"
            focusable="false"
        >
            <g transform="translate(-123 -121)" fill="#FFAD00">
                <path
                    className="commit-bird-near"
                    d="M136 336C280 431 511 498 705 516L439 632C292 603 162 481 136 336Z"
                />
                <path
                    className="commit-bird-far"
                    d="M457 453C632 409 809 283 913 127C939 252 891 369 768 499Q636 484 457 453Z"
                />
                <path
                    fill="#FFF2DC"
                    d="M767 499C826 411 885 437 949 490C852 496 854 566 783 634C712 702 624 707 551 722C387 754 231 837 129 933C294 736 537 638 797 501Z"
                />
            </g>
        </svg>
    );
}
