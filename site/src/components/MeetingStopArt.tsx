import { people, spoken } from "@/content/meeting";
import { t } from "@/lib/i18n";
import { FUNNEL } from "./MeetingScene";

/*
 * What a stop of the example meeting draws on or leaves behind, drawn small for
 * the static layout (docs/landing.md › One meeting, start to finish): a line of the
 * call, the chart in its box, the row in History. In the scroll-driven layout the
 * scene shows the same things large, so these step aside. Pictures only: the stop's
 * own words say it.
 */
function Said({ line }: { line: number }) {
    const said = spoken[line];
    if (!said) return null;
    return (
        <p className="art-said">
            <b>{people[said.who]}</b>
            {t(said.textKey)}
        </p>
    );
}

export function MeetingStopArt({ id }: { id: string }) {
    return (
        <div className="art" aria-hidden="true">
            {id === "start" && <Said line={0} />}
            {id === "ask" && <Said line={1} />}
            {id === "screen" && (
                <div className="art-chart">
                    <p>
                        <b>{t("site.scene.share.figure")}</b>
                        {t("site.scene.share.note")}
                    </p>
                    <ol>
                        {FUNNEL.map((step) => (
                            <li key={step.labelKey}>
                                <span>{t(step.labelKey)}</span>
                                <span className="share-bar">
                                    <span style={{ width: `${step.value}%` }} />
                                </span>
                            </li>
                        ))}
                    </ol>
                </div>
            )}
            {id === "end" && (
                <p className="art-row">
                    <b>{t("site.meeting.end.saved")}</b>
                    {t("site.meeting.end.savedMeta")}
                </p>
            )}
        </div>
    );
}
