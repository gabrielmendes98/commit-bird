import { GoldThread, Briefing } from "@/components/Cinema";
import { ClosingBand } from "@/components/ClosingBand";
import { CodeDemo } from "@/components/CodeDemo";
import { Hero } from "@/components/Hero";
import { MeetingClock } from "@/components/MeetingClock";
import { DecisionTrail } from "@/components/DecisionTrail";
import { Download } from "@/components/Download";
import { SetupSteps } from "@/components/SetupSteps";
import { SiteFooter } from "@/components/SiteFooter";
import { SiteHeader } from "@/components/SiteHeader";
import { WhatGoesWhere } from "@/components/WhatGoesWhere";
import { WhatYouGet } from "@/components/WhatYouGet";
import { WorkspaceSwitcher } from "@/components/WorkspaceSwitcher";
import { t } from "@/lib/i18n";

/* The whole page (docs/landing.md). Rendered to HTML at build time. */
export function LandingPage() {
    return (
        <div id="top">
            <a href="#content" className="skip">
                {t("site.nav.skip")}
            </a>
            <SiteHeader />
            <main id="content">
                <Hero />
                <WhatYouGet />
                <GoldThread />
                <MeetingClock />
                <Briefing />
                <DecisionTrail />
                <WorkspaceSwitcher />
                <CodeDemo />
                <Download />
                <SetupSteps />
                <WhatGoesWhere />
                <ClosingBand />
            </main>
            <SiteFooter />
        </div>
    );
}
