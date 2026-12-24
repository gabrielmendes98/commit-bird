import type { ReactNode } from "react";
import { checkoutTicket } from "@/content/workspaces";
import { t } from "@/lib/i18n";
import { CodeArt, ToolMark } from "./CodeArt";
import { Icon } from "./Icon";
import { CommitBird } from "./CommitBird";

const copy = (key: string, tool?: string) =>
    t("site.code." + key, { number: checkoutTicket.number, tool: tool ?? "" });
const tools = ["claude", "codex"] as const;
type Tool = (typeof tools)[number];

function ByAuthor({ children }: { children: (author: Tool, reviewer: Tool) => ReactNode }) {
    return tools.map((tool) => (
        <span key={tool} data-by={tool} hidden={tool !== "claude"}>
            {children(tool, tool === "claude" ? "codex" : "claude")}
        </span>
    ));
}

function StartingPoint() {
    return (
        <div className="cd-lead">
            <div className="cd-brand">
                <CommitBird />
                {copy("example")}
            </div>
            <h2>
                {copy("title")} <em>{copy("accent")}</em>
            </h2>
            <p>{copy("intro")}</p>
            <div className="cd-sources" role="group" aria-label={copy("paths")}>
                {(["local", "ticket"] as const).map((id) => (
                    <button type="button" key={id} data-source={id} aria-pressed={id === "local"}>
                        <Icon name={id === "local" ? "folder" : "board"} />
                        <span>
                            <strong>{copy(id)}</strong>
                            <small>{copy(id === "local" ? "localDetail" : "origin")}</small>
                        </span>
                        <Icon name="check" />
                    </button>
                ))}
            </div>
        </div>
    );
}

function Diff({ pair = false }: { pair?: boolean }) {
    return (
        <>
            <p className="cd-prompt">
                <Icon name="prompt" />
                {copy("prompt")}
            </p>
            <div className="cd-diff">
                <div className="cd-file">
                    <Icon name="code" />
                    src/checkout.ts
                    <small aria-hidden="true">
                        +1 <span>−1</span>
                    </small>
                </div>
                <div className="cd-minus">
                    <span>−</span>
                    <code data-old>{"if (fails > 5) alertOps()"}</code>
                </div>
                <div className="cd-plus">
                    <span>+</span>
                    <code data-new>{"if (fails === 3) alertOps()"}</code>
                </div>
            </div>
            <div className="cd-result">
                <Icon name="check" />
                {pair ? (
                    <>
                        <span data-steps="finding">{copy("committed")}</span>
                        <span data-steps="fixed passed">{copy("fixed")}</span>
                    </>
                ) : (
                    <>
                        <span data-steps="local">
                            <ByAuthor>{(author) => copy("saved", copy(author))}</ByAuthor>
                        </span>
                        <span data-steps="ticket" hidden>
                            <ByAuthor>{(author) => copy("commit", copy(author))}</ByAuthor>
                        </span>
                    </>
                )}
            </div>
        </>
    );
}

function Studio() {
    return (
        <div className="cd-shell">
            <div className="cd-bar">
                <div className="cd-branch">
                    <Icon name="branch" />
                    <div data-steps="local">
                        <strong>{t("site.workspaces.amber.project")} · main</strong>
                        <small>{copy("folder")}</small>
                    </div>
                    <div data-steps="ticket" hidden>
                        <strong>{copy("tracked")}</strong>
                        <small>{copy("tree")}</small>
                    </div>
                </div>
                <button type="button" data-action="replay" aria-label={copy("replay")}>
                    <Icon name="replay" />
                    <span>{copy("replay")}</span>
                </button>
            </div>
            <div className="cd-tabs" role="group" aria-label={copy("tools")}>
                {tools.map((tool) => (
                    <button
                        type="button"
                        key={tool}
                        data-tool={tool}
                        aria-pressed={tool === "claude"}
                    >
                        <ToolMark tool={tool} />
                        {copy(tool)}
                    </button>
                ))}
            </div>
            <div className="cd-listing">
                <Diff />
            </div>
            <div className="cd-report">
                <div data-steps="local">
                    <strong>{copy("direct")}</strong>
                    <p>{copy("directDetail")}</p>
                </div>
                <div data-steps="ticket" hidden>
                    <strong>{copy("optional")}</strong>
                    <p>{copy("reviewDetail")}</p>
                </div>
                <button type="button" className="cd-go" data-action="review">
                    <span data-steps="local">{copy("tryReview")}</span>
                    <span data-steps="ticket" hidden>
                        <ByAuthor>{(_, reviewer) => copy("review", copy(reviewer))}</ByAuthor>
                    </span>
                    <Icon name="out" />
                </button>
                <noscript>
                    <p>{copy("static")}</p>
                </noscript>
            </div>
        </div>
    );
}

function Person({ role }: { role: "author" | "reviewer" }) {
    return (
        <div className="cd-person">
            <ByAuthor>
                {(author, reviewer) => {
                    const tool = role === "author" ? author : reviewer;
                    return (
                        <>
                            <ToolMark tool={tool} />
                            {copy(tool)}
                        </>
                    );
                }}
            </ByAuthor>
            <small>{copy(role)}</small>
        </div>
    );
}

function Findings() {
    return (
        <div className="cd-pane cd-reader">
            <Person role="reviewer" />
            <div className="cd-feedback">
                {(["finding", "fix", "passed"] as const).map((key) => (
                    <p key={key} data-steps={key === "fix" ? "fixed" : key}>
                        {copy(key)}
                    </p>
                ))}
            </div>
            <div className="cd-checks" data-steps="finding fixed passed">
                <div>
                    {copy("third")}
                    <strong>
                        <Icon name="check" />
                        {copy("alert")}
                    </strong>
                </div>
                <div>
                    {copy("fourth")}
                    <strong data-steps="finding">
                        <Icon name="alert" />
                        {copy("repeat")}
                    </strong>
                    <strong data-steps="fixed passed">
                        <Icon name="check" />
                        {copy("quiet")}
                    </strong>
                </div>
            </div>
        </div>
    );
}

function PairReview() {
    return (
        <div className="cd-review" hidden>
            <CodeArt pair />
            <h2>{copy("pair")}</h2>
            <p>{copy("pairDetail")}</p>
            <div className="cd-task">
                <Icon name="branch" />
                <strong>{copy("tracked")}</strong> · {copy("tree")}
            </div>
            <div className="cd-duet">
                <div className="cd-pane cd-writer">
                    <Person role="author" />
                    <div className="cd-listing">
                        <Diff pair />
                    </div>
                </div>
                <Findings />
                <div className="cd-seal">
                    <CommitBird />
                </div>
            </div>
            <div className="cd-actions">
                <button type="button" data-action="back" aria-label={copy("back")}>
                    <Icon name="back" />
                    <span>{copy("back")}</span>
                </button>
                <button type="button" data-action="next" className="cd-go">
                    <span data-steps="finding">
                        <ByAuthor>{(author) => copy("send", copy(author))}</ByAuthor>
                    </span>
                    <span data-steps="fixed">{copy("again")}</span>
                    <span data-steps="passed">{copy("preview")}</span>
                    <Icon name="out" />
                </button>
                <button type="button" data-action="swap" aria-label={copy("swap")}>
                    <Icon name="swap" />
                    <span>{copy("swap")}</span>
                </button>
            </div>
            <small>{copy("accounts")}</small>
        </div>
    );
}

function PullRequest() {
    return (
        <div className="cd-pull" hidden>
            <div className="pr-frame">
                <div className="pr-label">
                    <CommitBird />
                    {copy("draftDetail")}
                </div>
                <h2>
                    <span data-steps="draft">
                        {copy("prPreview")} <em>{copy("prAccent")}</em>
                    </span>
                    <span data-steps="opened">
                        {copy("prOpened")} <em>{copy("prOpenedAccent")}</em>
                    </span>
                </h2>
                <div className="pr-card">
                    <div className="pr-meta">
                        <span>
                            <Icon name="branch" />
                            {copy("prRepository")}
                        </span>
                        <strong data-steps="draft">{copy("prLabel")}</strong>
                        <strong data-steps="opened">{copy("prNumber")}</strong>
                    </div>
                    <h3>{copy("draftTitle")}</h3>
                    <div className="pr-branch" role="group" aria-label={copy("prCompare")}>
                        <code>checkout-alerts</code>
                        <Icon name="out" />
                        <code>main</code>
                    </div>
                    <div className="pr-summary">
                        <div>
                            <Icon name="ticket" />
                            {copy("tracked")}
                        </div>
                        <div>
                            <Icon name="code" />
                            {copy("prChanges")}
                        </div>
                    </div>
                    <div className="pr-body">
                        <div className="cd-listing">
                            <div className="cd-diff">
                                <div className="cd-file">
                                    <Icon name="code" />
                                    src/checkout.ts
                                </div>
                                <div className="cd-minus">
                                    <span>−</span>
                                    <code>{"if (fails > 5) alertOps()"}</code>
                                </div>
                                <div className="cd-plus">
                                    <span>+</span>
                                    <code>{"if (fails === 3) alertOps()"}</code>
                                </div>
                            </div>
                        </div>
                        <div className="pr-review">
                            <strong>
                                <Icon name="check" />
                                {copy("prCheck")}
                            </strong>
                            <ByAuthor>
                                {(author, reviewer) => (
                                    <>
                                        {copy(author)} → {copy(reviewer)}
                                    </>
                                )}
                            </ByAuthor>
                            <strong>
                                <Icon name="check" />
                                {copy("prTest")}
                            </strong>
                            <span>{copy("prTestDetail")}</span>
                        </div>
                    </div>
                </div>
                <p className="pr-status">
                    <span data-steps="draft">{copy("prInfo")}</span>
                    <span data-steps="opened">{copy("prReady")}</span>
                </p>
                <div className="pr-actions">
                    <button type="button" data-action="return">
                        <Icon name="back" />
                        {copy("prReview")}
                    </button>
                    <button type="button" data-action="next" className="cd-go">
                        <span data-steps="draft">{copy("prCreate")}</span>
                        <span data-steps="opened">{copy("replay")}</span>
                        <Icon name="out" />
                    </button>
                </div>
            </div>
        </div>
    );
}

/** A self-contained Windows example. The selected tool and all code are illustrative. */
export function CodeDemo() {
    return (
        <section className="wrap" id="code" aria-label={copy("title") + " " + copy("accent")}>
            <fieldset className="cd-demo" disabled aria-label={copy("example")}>
                <div className="cd-studio">
                    <CodeArt />
                    <StartingPoint />
                    <Studio />
                </div>
                <PairReview />
                <PullRequest />
                <svg aria-hidden="true" className="cd-trail">
                    <path pathLength="1" />
                </svg>
                <span className="cd-flight">
                    <CommitBird />
                </span>
            </fieldset>
            <span role="status" className="sr-only"></span>
        </section>
    );
}
