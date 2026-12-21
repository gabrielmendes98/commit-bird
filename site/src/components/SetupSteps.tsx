import { Fragment, type ReactNode } from "react";
import keyField from "@/content/key-field.json";
import { t } from "@/lib/i18n";
import { shortcutLabel } from "@/lib/keys";
import { primaryLink, windowsDownload } from "@/lib/links";
import { BuildCommands } from "./BuildCommands";
import { Icon } from "./Icon";
import { KeyCombo } from "./KeyCap";
import { OverlayDemo } from "./OverlayDemo";
import { SectionHeading } from "./SectionHeading";

const SYSTEMS = ["windows", "mac"] as const;

/** What a step ends with: one line, level with the last line of its neighbours. */
function Foot({ label, children }: { label: string; children: ReactNode }) {
    return (
        <dl className="step-foot">
            <dt>{label}</dt>
            <dd>{children}</dd>
        </dl>
    );
}

/*
 * A real sequence, so it is a numbered list (docs/landing.md › Set up). Each step
 * shows the thing itself: the commands that build the app on each system (checked
 * against rust/README.md and ../README.md by check-facts), the AI agent card of the app's Settings
 * page (drawn, with the app's own words), and the keys that start a
 * session.
 */
export function SetupSteps() {
    const source = windowsDownload.kind === "source";
    return (
        <section id="setup" aria-labelledby="setup-title" className="section border-t border-rule">
            <div className="wrap">
                <SectionHeading id="setup-title" text={t("site.setup.title")} />
                <ol className="steps">
                    <li className="step">
                        <div className="step-art">
                            {source ? (
                                <div className="term-window">
                                    <p className="term-bar" aria-hidden="true">
                                        {t("site.setup.get.shell")}
                                        <span className="call-win">
                                            <Icon name="win-min" />
                                            <Icon name="win-max" />
                                            <Icon name="win-close" />
                                        </span>
                                    </p>
                                    <pre className="term" aria-label={t("site.setup.get.commands")}>
                                        {SYSTEMS.map((system) => (
                                            <Fragment key={system}>
                                                <span className="term-os">
                                                    {t(`site.action.${system}`)}
                                                </span>
                                                <BuildCommands system={system} />
                                            </Fragment>
                                        ))}
                                    </pre>
                                </div>
                            ) : (
                                <p className="step-file">
                                    <Icon name="download" />
                                    {t(`site.download.format.${windowsDownload.kind}`)}
                                </p>
                            )}
                        </div>
                        <h3 className="step-title">{t("site.setup.get.title")}</h3>
                        <p className="step-body">
                            {t(source ? "site.setup.get.source" : "site.setup.get.download")}
                        </p>
                        <Foot label={t("site.setup.get.foot")}>
                            <span className="foot-links">
                                <a href={primaryLink.href} className="text-link">
                                    {t("site.action.windows")} <span aria-hidden="true">→</span>
                                </a>
                                <a href="#mac-setup" className="text-link">
                                    {t("site.action.mac")} <span aria-hidden="true">→</span>
                                </a>
                            </span>
                        </Foot>
                    </li>
                    <li className="step">
                        {/* The AI agent card of Settings, drawn with the words the app uses. */}
                        <div className="step-art step-field" aria-hidden="true">
                            <div className="field-card">
                                <span className="field-title">{keyField.card}</span>
                                <span>
                                    <span className="field-label">{keyField.provider.label}</span>
                                    <span className="field-input field-value">
                                        {keyField.provider.value}
                                    </span>
                                </span>
                                <span>
                                    <span className="field-label">{keyField.label}</span>
                                    <span className="field-input">{keyField.placeholder}</span>
                                </span>
                            </div>
                        </div>
                        <h3 className="step-title">{t("site.setup.key.title")}</h3>
                        <p className="step-body">{t("site.setup.key.body")}</p>
                        <Foot label={t("site.setup.key.kept")}>{t("site.setup.key.place")}</Foot>
                    </li>
                    <li className="step">
                        <div className="step-art step-keys">
                            <KeyCombo shortcut="HOTKEY" />
                            <OverlayDemo
                                className="step-overlay"
                                variant="compact"
                                status="recording"
                                label={t("site.overlay.status.recording")}
                                markdown={t("site.overlay.listening", {
                                    keys: shortcutLabel("HOTKEY"),
                                })}
                                caption={t("site.setup.start.overlay")}
                            />
                        </div>
                        <h3 className="step-title">{t("site.setup.start.title")}</h3>
                        <p className="step-body">{t("site.setup.start.body")}</p>
                        <Foot label={t("site.setup.start.ask")}>
                            <KeyCombo shortcut="SCREEN_ASSIST_HOTKEY" size="sm" />
                        </Foot>
                    </li>
                </ol>
            </div>
        </section>
    );
}
