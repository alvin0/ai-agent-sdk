use super::*;

mod messages;
pub use messages::*;
mod events;
pub use events::*;

publish! {
    emit_team
    #[doc = "Public identities, delivery values, and event records for local and remote A2A."]
    imports [
        type_only [[TeamProgressEvent]]
            from "./team-progress.ts";
        type_only [[TeamTimelineEvent]]
            from "./team-timeline.ts";
        type_only [[ContentBlock]]
            from "../../message/index.ts";
        type_only [[AgentRunEvent]]
            from "../mode/run-agent.ts";
        type_only [[SdkLogger]]
            from "../../logging/types.ts";
        type_export [[AgentMessageSource]]
            from "../../message/index.ts";
        type_export [[AgentTeamMemberOptions]]
            from "../define/session.ts";
    ]
    items [
        AgentMessageDelivery,
        AgentMemberOutcome,
        AgentTeamMember,
        LinkedAgentResult,
        LinkedAgentSendInput,
        LinkedAgentTransport,
        LinkAgentOptions,
        SendAgentMessageRequest,
        AgentMessageRecord,
        SendAgentMessageResult,
        AgentTeamEvent,
        AgentTeamOptions,
    ]
}
