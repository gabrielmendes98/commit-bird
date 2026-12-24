import { accounts, organizations, type Organization } from "@/content/workspaces";
import { t } from "@/lib/i18n";
import { Icon } from "./Icon";
import { CommitBird } from "./CommitBird";
import { WorkspaceArt, WorkspaceWings } from "./WorkspaceArt";

const copy = (key: string, vars?: Record<string, string>) => t(`site.workspaces.${key}`, vars);

function Initial({ id, name }: { id: string; name: string }) {
    return (
        <span className={`ws-face ${id}`} aria-hidden="true">
            {name[0]?.toUpperCase()}
        </span>
    );
}

function RailButton({ org }: { org?: Organization }) {
    const id = org?.id ?? "personal";
    const name = org?.name ?? copy("personal");
    return (
        <button
            type="button"
            data-workspace={id}
            aria-label={copy("show", { name })}
            aria-pressed={id === "amber"}
            hidden={!!org && !org.sample}
        >
            <Initial id={id} name={name} />
            <span className="ws-tip" aria-hidden="true">
                {name}
            </span>
        </button>
    );
}

function Cards({ org }: { org?: Organization }) {
    if (!org?.sample)
        return (
            <div className="ws-empty">
                <span data-board>
                    <Icon name="board" />
                    {copy("emptyBoard")}
                </span>
                <span data-projects>
                    <Icon name="folder" />
                    {copy("emptyProjects")}
                </span>
            </div>
        );
    const { number, assignee } = org.sample;
    const owner = accounts[assignee].name;
    const project = copy(`${org.id}.project`);
    return (
        <>
            <div data-board>
                <p className="ws-list">
                    {copy("todo")} <span>1</span>
                </p>
                <div className="ws-ticket">
                    <div className="ws-meta">
                        <Icon name="ticket" />#{number} · {project}
                    </div>
                    <strong>{copy(`${org.id}.ticket`)}</strong>
                    <div className="ws-owner">
                        <Initial id={assignee} name={owner} />
                        {owner}
                        {org.id === "amber" && (
                            <a href="#code" data-open-ticket>
                                {copy("openCode")} <Icon name="out" />
                            </a>
                        )}
                    </div>
                </div>
            </div>
            <div data-projects className="ws-ticket">
                <div className="ws-meta">
                    <Icon name="folder" />
                    {org.name}
                </div>
                <strong>{project}</strong>
                <div className="ws-owner">
                    <Icon name="board" />
                    {copy("projectStats")}
                </div>
            </div>
        </>
    );
}

function Workspace({ org }: { org?: Organization }) {
    const id = org?.id ?? "personal";
    return (
        <div
            className="ws-panel"
            data-panel={id}
            data-account={org?.account}
            hidden={id !== "amber"}
        >
            <header>
                <Icon name={org ? "organization" : "pc"} />
                <div>
                    <h3>{org?.name ?? copy("personal")}</h3>
                    <p>
                        {org ? `${accounts[org.account].login} · ${copy(org.role)}` : copy("local")}
                    </p>
                </div>
            </header>
            <div className="ws-tabs">
                <button type="button" data-view="board" aria-pressed="true">
                    <Icon name="board" />
                    {copy("board")}
                </button>
                <button type="button" data-view="projects" aria-pressed="false">
                    <Icon name="folder" />
                    {copy("projects")}
                </button>
            </div>
            <div className="ws-content">
                <Cards org={org} />
            </div>
            <div className="ws-note">
                <Icon name="check" />
                <span>{copy(org ? "active" : "personalActive")}</span>
                <span>{copy("justAdded")}</span>
            </div>
        </div>
    );
}

function WorkspacePicker() {
    return (
        <div
            className="ws-picker"
            id="workspace-picker"
            role="group"
            aria-labelledby="add-workspace-title"
            hidden
        >
            <h3 id="add-workspace-title">{copy("open")}</h3>
            <p>{copy("choose")}</p>
            <label>
                {copy("account")}
                <select autoComplete="off">
                    {Object.entries(accounts).map(([key, account]) => (
                        <option key={key} value={key}>
                            {account.login}
                        </option>
                    ))}
                </select>
            </label>
            <h4>{copy("orgs")}</h4>
            <ul>
                {organizations.map((org) => (
                    <li key={org.id} data-candidate={org.id} data-account={org.account}>
                        <Initial id={org.id} name={org.name} />
                        <div>
                            {org.name}
                            <small>{copy(org.role)}</small>
                        </div>
                        <button type="button" aria-label={copy("addName", { name: org.name })}>
                            {copy("add")}
                        </button>
                        <span className="ws-added">
                            <Icon name="check" />
                            {copy("added")}
                        </span>
                    </li>
                ))}
            </ul>
            <div className="ws-picker-foot">
                <span role="status" hidden>
                    {copy("all")}
                </span>
                <button type="button" data-done>
                    {copy("done")}
                </button>
            </div>
        </div>
    );
}

/** Static sample first. The browser only toggles the panels and choices rendered here. */
export function WorkspaceSwitcher() {
    return (
        <section id="workspaces" className="wrap" aria-labelledby="workspaces-title">
            <div className="ws-demo">
                <WorkspaceArt />
                <div className="ws-intro">
                    <WorkspaceWings />
                    <h2 id="workspaces-title">
                        {copy("title")} <em>{copy("accent")}</em>
                    </h2>
                    <p>{copy("body")}</p>
                    <button
                        type="button"
                        className="ws-cta"
                        aria-expanded="false"
                        aria-controls="workspace-picker"
                        hidden
                    >
                        <span>
                            <Icon name="plus" />
                            {copy("open")}
                        </span>
                        <span>
                            <Icon name="board" />
                            {copy("back")}
                        </span>
                    </button>
                    <small>
                        <Icon name="pc" />
                        {copy("example")}
                    </small>
                    <noscript>
                        <p>{copy("static")}</p>
                    </noscript>
                </div>
                <div className="ws-stage">
                    <fieldset className="ws-app" disabled aria-label={copy("example")}>
                        <div className="ws-window">
                            <div className="ws-rail" role="group" aria-label={copy("switch")}>
                                <span className="ws-home">
                                    <CommitBird />
                                </span>
                                <RailButton />
                                {organizations.map((org) => (
                                    <RailButton key={org.id} org={org} />
                                ))}
                                <button
                                    type="button"
                                    data-add
                                    aria-label={copy("open")}
                                    aria-controls="workspace-picker"
                                    hidden
                                >
                                    <span className="ws-face">
                                        <Icon name="plus" />
                                    </span>
                                </button>
                                <button type="button" data-reset aria-label={copy("reset")} hidden>
                                    <Icon name="replay" />
                                    <span className="ws-tip" aria-hidden="true">
                                        {copy("reset")}
                                    </span>
                                </button>
                            </div>
                            <Workspace />
                            {organizations.map((org) => (
                                <Workspace key={org.id} org={org} />
                            ))}
                        </div>
                        <WorkspacePicker />
                    </fieldset>
                    <span className="sr-only" role="status"></span>
                </div>
            </div>
        </section>
    );
}
