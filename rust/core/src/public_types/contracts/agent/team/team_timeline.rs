//! Core contract schema for `agent/team/team-timeline.ts`.

use crate::public_types::contracts::agent::accounting::report::RunUsageReport;
use crate::public_types::contracts::agent::r#loop::event_types::ExhaustedBudget;
use crate::public_types::contracts::observation::event::OperationStatus;
use crate::public_types::*;

include!("team_timeline/status.rs");
include!("team_timeline/delivery.rs");
include!("team_timeline/timeline.rs");

publish_schema! {
    emit {
        comment("Host-only team facts. Emitted through AgentTeamEvent; never injected into model history.");
        link(type_only [[RunUsageReport]] from "../accounting/report.ts");
        link(type_only [[ExhaustedBudget]] from "../loop/event-types.ts");
        link(type_only [[OperationStatus]] from "../../observation/event.ts");
        item(TeamWakeReason);
        item(TeamSettlementStatus);
        item(TeamActivation);
        item(TeamSpawnRejection);
        item(TeamTimelineData);
        item(TeamTimelineEvent);
        item(TeamMemberSnapshot);
        item(TeamSnapshot);
    }
}
