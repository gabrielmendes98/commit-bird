import { Fragment } from "react";
import { BuildCommands } from "./BuildCommands";
import { env, macPackages } from "@/lib/env";
import { t } from "@/lib/i18n";
import { buildLinks, links, windowsDownload } from "@/lib/links";
import { DownloadThreads, DownloadTile, DownloadsFolder } from "./DownloadArt";
import { Icon } from "./Icon";
import { CommitBird } from "./CommitBird";

const { kind } = windowsDownload;
const format = t(`site.download.format.${kind}`);
const details =
    kind === "source"
        ? ""
        : [
              env.version && t("site.download.version", { version: env.version }),
              env.megabytes && t("site.download.size", { size: env.megabytes }),
              env.preview && t("site.download.unsigned"),
              env.official && t("site.download.signed"),
          ]
              .filter(Boolean)
              .join(" · ");
const requirement = t(`site.download.requirements.${kind}`);

function Digest({ sha256 }: { sha256: string }) {
    return (
        <details className="dl-digest">
            <summary>{t("site.download.digest")}</summary>
            <code>{sha256}</code>
        </details>
    );
}

function WindowsLink({ retry = false }: { retry?: boolean }) {
    return (
        <a
            href={windowsDownload.href}
            download
            target="_blank"
            rel="noopener"
            className={retry ? "dl-link" : "btn dl-action"}
        >
            <Icon name="download" />
            {t(retry ? "site.download.retry" : windowsDownload.labelKey)}
        </a>
    );
}

function TopLine({ back, direct = false }: { back?: string; direct?: boolean }) {
    return (
        <div className="dl-top">
            <span>
                <CommitBird />
                {t(direct ? "site.nav.download" : "site.brand.name")}
            </span>
            {back && (
                <a className="dl-link" href={back}>
                    <Icon name="back" /> {t("site.download.back")}
                </a>
            )}
        </div>
    );
}

function DirectDownload() {
    return (
        <div className="dl-page dl-direct">
            <DownloadThreads scene="direct" />
            <TopLine direct />
            <div className="dl-hero">
                <div>
                    <h2 className="heading">
                        {t("site.brand.name")} <em>{t("site.download.for")}</em>
                    </h2>
                    <p>{t("site.download.body")}</p>
                    <WindowsLink />
                    <div className="dl-spec">
                        <Icon name="pc" /> {t("site.download.windows")} · {format}
                    </div>
                    {kind === "source" && <div className="dl-needs">{requirement}</div>}
                    {details && <div className="dl-needs">{details}</div>}
                    {env.sha256 && <Digest sha256={env.sha256} />}
                    <a className="dl-link" href={links.releases} target="_blank" rel="noopener">
                        {t(env.official ? "site.download.notes" : "site.download.releases")}
                        <Icon name="out" />
                    </a>
                </div>
                <DownloadTile />
            </div>
            <div className="dl-links">
                <a className="dl-link" href="#platforms">
                    {t("site.download.other")} <Icon name="out" />
                </a>
                <a className="dl-link" href="#install">
                    {t("site.download.guide")} <Icon name="document" />
                </a>
            </div>
        </div>
    );
}

function PlatformPicker() {
    return (
        <div
            id="platforms"
            className="dl-page dl-picker"
            tabIndex={-1}
            role="group"
            aria-labelledby="platform-title"
        >
            <DownloadThreads scene="paper" />
            <TopLine back="#download" />
            <div className="dl-options">
                <h2 className="heading" id="platform-title">
                    {t("site.download.choose")} <em>{t("site.download.platform")}</em>
                </h2>
                <div className="dl-systems">
                    {(["windows", "mac"] as const).map((os) => {
                        const windows = os === "windows";
                        return (
                            <div className="dl-system" key={os}>
                                <div className="dl-os">
                                    {windows ? (
                                        <Icon name="pc" />
                                    ) : (
                                        <svg
                                            className="icon"
                                            viewBox="0 0 58 56"
                                            aria-hidden="true"
                                        >
                                            <rect
                                                x="6"
                                                y="7"
                                                width="46"
                                                height="34"
                                                rx="4"
                                                fill="currentColor"
                                            />
                                            <g transform="translate(17 12) scale(.029)">
                                                <CommitBird />
                                            </g>
                                            <path
                                                d="M1 44h56q-1 5-8 5H9q-7 0-8-5Z"
                                                fill="currentColor"
                                            />
                                        </svg>
                                    )}
                                    <div>
                                        <h3>{t(`site.action.${os}`)}</h3>
                                        {t(`site.download.${os}`)}
                                    </div>
                                </div>
                                <p>
                                    {windows
                                        ? format
                                        : t(
                                              macPackages.length
                                                  ? "site.download.macReady"
                                                  : "site.download.macBuild",
                                          )}
                                    <br />
                                    {windows
                                        ? details || requirement
                                        : macPackages.length
                                          ? macPackages
                                                .map((pkg) =>
                                                    t(
                                                        pkg.target === "macos-aarch64"
                                                            ? "site.download.macArm"
                                                            : "site.download.macIntel",
                                                    ),
                                                )
                                                .join(" · ")
                                          : t("site.download.macNeeds")}
                                </p>
                                {windows ? (
                                    <>
                                        {env.sha256 && <Digest sha256={env.sha256} />}
                                        <WindowsLink />
                                    </>
                                ) : (
                                    <a href="#mac-setup" className="dl-action">
                                        <Icon name={macPackages.length ? "download" : "code"} />{" "}
                                        {t(
                                            macPackages.length
                                                ? "site.download.macChoose"
                                                : "site.download.view",
                                        )}
                                    </a>
                                )}
                            </div>
                        );
                    })}
                </div>
                <p className="dl-key">
                    <Icon name="waveform" />
                    {t("site.download.key")}
                </p>
            </div>
        </div>
    );
}

function Commands({ system }: { system: keyof typeof buildLinks }) {
    return (
        <div className="dl-commands">
            <pre>
                <BuildCommands system={system} />
            </pre>
            <a className="dl-link" href={buildLinks[system]}>
                {t("site.download.instructions")} <Icon name="out" />
            </a>
        </div>
    );
}

function MacSetup() {
    return (
        <div
            className="dl-page dl-mac"
            id="mac-setup"
            tabIndex={-1}
            role="group"
            aria-labelledby="mac-title"
        >
            <TopLine back="#platforms" />
            <div className="dl-guide-body">
                <h2 className="heading" id="mac-title">
                    {t(macPackages.length ? "site.download.macGet" : "site.download.build")}{" "}
                    <em>{t("site.download.macTitle")}</em>
                </h2>
                {macPackages.length > 0 && (
                    <>
                        <p>{t("site.download.macGuide")}</p>
                        <div className="dl-mac-downloads">
                            {macPackages.map((pkg) => (
                                <div key={pkg.target}>
                                    <a
                                        href={pkg.href}
                                        download
                                        data-mac={pkg.target}
                                        className="btn dl-action"
                                    >
                                        <Icon name="download" />{" "}
                                        {t(
                                            pkg.target === "macos-aarch64"
                                                ? "site.download.macArm"
                                                : "site.download.macIntel",
                                        )}
                                    </a>
                                    <p>
                                        v{pkg.version} · {pkg.size} MB · ZIP
                                    </p>
                                    <a className="dl-link" href={pkg.notes}>
                                        {t("site.download.notes")}
                                    </a>
                                    <Digest sha256={pkg.sha256} />
                                </div>
                            ))}
                        </div>
                    </>
                )}
                {macPackages.length > 0 ? (
                    <details className="dl-digest">
                        <summary>{t("site.download.macBuild")}</summary>
                        <p>{t("site.download.macIntro")}</p>
                        <Commands system="mac" />
                    </details>
                ) : (
                    <>
                        <p>{t("site.download.macIntro")}</p>
                        <Commands system="mac" />
                    </>
                )}
                <a className="btn dl-action" href="#setup">
                    {t("site.download.done")} <Icon name="out" />
                </a>
            </div>
        </div>
    );
}

const steps = [
    ["#download", "site.nav.download"],
    ["#install", `site.download.step.${kind}`],
    ["#first-launch", "site.download.launch"],
] as const;

function Guide({ launch = false }: { launch?: boolean }) {
    const current = launch ? 2 : 1;
    const id = launch ? "first-launch" : "install";
    const source = kind === "source";
    return (
        <div
            id={id}
            tabIndex={-1}
            className="dl-page dl-guide"
            role="group"
            aria-labelledby={`${id}-title`}
        >
            <TopLine />
            <nav className="dl-progress" aria-label={t("site.download.progress")}>
                {steps.map(([href, label], i) => (
                    <Fragment key={href}>
                        {i > 0 && <i aria-hidden="true" />}
                        <a href={href} aria-current={i === current ? "step" : undefined}>
                            <span>{i < current ? <Icon name="check" /> : i + 1}</span>
                            {t(label)}
                        </a>
                    </Fragment>
                ))}
            </nav>
            <div className="dl-guide-body">
                {launch ? (
                    <div className="dl-listen">
                        <CommitBird />
                    </div>
                ) : (
                    <DownloadsFolder />
                )}
                <h2 className="heading" id={`${id}-title`}>
                    {t(launch ? "site.download.try" : `site.download.start.${kind}`)}{" "}
                    <em>{t(launch ? "site.download.sample" : `site.download.file.${kind}`)}</em>
                </h2>
                <p>
                    {t(
                        launch
                            ? source
                                ? "site.download.firstSource"
                                : "site.download.first"
                            : `site.download.how.${kind}`,
                    )}
                </p>
                {source && !launch && <Commands system="windows" />}
                <div className="dl-advance">
                    <a className="dl-link" href={launch ? "#install" : "#download"}>
                        <Icon name="back" /> {t("site.download.back")}
                    </a>
                    <a className="btn dl-action" href={launch ? "#spotlight" : "#first-launch"}>
                        {t(launch ? "site.download.demo" : "site.download.next")}{" "}
                        <Icon name="out" />
                    </a>
                </div>
                {launch ? (
                    <a href="#setup" className="dl-link">
                        {t("site.download.done")} <Icon name="down" />
                    </a>
                ) : (
                    <WindowsLink retry />
                )}
            </div>
        </div>
    );
}

export function Download() {
    return (
        <section id="download" className="wrap" aria-label={t("site.action.get")}>
            <div className="dl-stage">
                <DownloadThreads scene="guide" />
                <PlatformPicker />
                <MacSetup />
                <Guide />
                <Guide launch />
                <DirectDownload />
            </div>
        </section>
    );
}
