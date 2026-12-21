//! Core contract schema for `agent/team/team-internal.ts`.

use crate::public_types::AgentMemberOutcome;
use crate::public_types::AgentTeamMember;
use crate::public_types::contracts::agent::tool::definition::ToolRunContext;
use crate::public_types::*;
schema_ref!(host TeamResults => "TeamResults");

literals! {
    internal inline TeamInternalsTakeResultsResultValueKeyValue {
        Take => "take",
    }
}

literals! {
    internal inline TeamInternalsCaptureResultsResultValueKeyValue {
        Capture => "capture",
    }
}

record! {
    exported named host TeamInternals {
        #[doc = "Host admission hooks run before wake-up input is accepted. Throw to refuse work."]
        method guard_wake: JsFn<(Arg<symbols::Guard, JsFn<(Arg<symbols::Target, String>,), Void>>,), JsFn<(),
            Void>> => "guardWake";
        method guard_wait: JsFn<(Arg<symbols::Guard, JsFn<(Arg<symbols::Sender, String>,
            Arg<symbols::Targets, ReadonlyArray<String>>,), Void>>,), JsFn<(), Void>> => "guardWait";
        #[doc = "Claim compact results; shares delivery state with wait_agents."]
        method take_results: JsFn<(Arg<symbols::Sender, String>, Arg<symbols::Targets,
            ReadonlyArray<String>>, OptArg<symbols::MaxBytes, f64>, OptArg<symbols::Settled,
            ReadonlyMap<String, AgentMemberOutcome>>,), ReturnType<Index<TeamResults,
            TeamInternalsTakeResultsResultValueKeyValue>>> => "takeResults";
        #[doc = "Register an active join against the same per-outcome delivery ledger as notices."]
        method capture_results: JsFn<(Arg<symbols::Sender, String>, Arg<symbols::Targets,
            ReadonlyArray<String>>, OptArg<symbols::Retained, bool>,), ReturnType<Index<TeamResults,
            TeamInternalsCaptureResultsResultValueKeyValue>>> => "captureResults";
        method wait_for_batch: JsFn<(Arg<symbols::Sender, String>, Arg<symbols::Targets,
            ReadonlyArray<String>>, Arg<symbols::WhenIdle, JsFn<(Arg<symbols::Target, String>,
            OptArg<symbols::Signal, AbortSignal>,), Promise<Void>>>, Arg<symbols::Ctx, ToolRunContext>,),
            Promise<Unknown>> => "waitForBatch";
        #[doc = "Keep a detached managed run busy until its outcome is published."]
        method track_settlement: JsFn<(Arg<symbols::Name, String>, Arg<symbols::Completion, Promise<Void>>,),
            Void> => "trackSettlement";
        #[doc = "Retain a managed worker's address while releasing its concurrency reservation."]
        method release_slot: JsFn<(Arg<symbols::Name, String>,), Void> => "releaseSlot";
        #[doc = "Claims released by cancelled joins since the last call, keyed by member."]
        method take_released_claims: JsFn<(Arg<symbols::Recipient, String>, Arg<symbols::Targets,
            ReadonlyArray<String>>,), ReadonlyMap<String, AgentMemberOutcome>> => "takeReleasedClaims";
        #[doc = "Whether the recipient already claimed the member's current settled outcome."]
        method result_delivered: JsFn<(Arg<symbols::Recipient, String>, Arg<symbols::Member, AgentTeamMember>,
            ), bool> => "resultDelivered";
    }
}

alias! {
    internal TeamInternalsFactory = JsFn<(Arg<symbols::Team, Obj>,), TeamInternals>;
}

publish_schema! {
    emit {
        comment("Internal managed-runtime bridge to an AgentTeam. Not exported from the package surface.");
        link(type_only [[ToolRunContext]] from "../tool/definition.ts");
        link(type_only [[TeamResults]] from "./team-results.ts");
        link(type_only [[AgentMemberOutcome], [AgentTeamMember]] from "./types.ts");
        item(TeamInternals);
        item(TeamInternalsFactory);
    }
}
