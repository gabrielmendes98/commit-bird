import { accounts, organizations, type Organization } from "@/content/workspaces";
import { t } from "@/lib/i18n";
import { Icon } from "./Icon";
import { WorkspaceArt, WorkspaceWings } from "./WorkspaceArt";

const copy = (key: string, vars?: Record<string, string>) => t(`site.workspaces.${key}`, vars);

function Initial({ id, name }: { id: string; name: string }) {
    return (
        <span className={`ws-face ${id}`} aria-hidden="true">
            {name[0]?.toUpperCase()}
        </span>
    );
}

function Cards({ org }: { org: Organization }) {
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
                    {org.name}/{copy(`${org.id}.project`).toLowerCase()}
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

function Project({ org }: { org: Organization }) {
    const id = org.id;
    return (
        <div
            className="ws-panel"
            data-panel={id}
            hidden={id !== "amber"}
        >
            <header>
                <Icon name="organization" />
                <div>
                    <h3>{org.name}</h3>
                    <p>
                        {accounts[org.account].login} · {copy(org.role)}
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
                <span>{copy("active")}</span>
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
                        <label className="ws-project-select">
                            {copy("switch")}
                            <select defaultValue="amber" autoComplete="off">
                                {organizations.map((org) => (
                                    <option key={org.id} value={org.id}>
                                        {copy(`${org.id}.project`)}
                                    </option>
                                ))}
                            </select>
                        </label>
                        <div className="ws-window">
                            {organizations.map((org) => (
                                <Project key={org.id} org={org} />
                            ))}
                        </div>
                    </fieldset>
                    <span className="sr-only" role="status"></span>
                </div>
            </div>
        </section>
    );
}
