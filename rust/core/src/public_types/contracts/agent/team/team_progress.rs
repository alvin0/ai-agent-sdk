//! Core contract schema for `agent/team/team-progress.ts`.

use crate::public_types::contracts::agent::team::team_timeline::TeamMemberSnapshot;
use crate::public_types::*;

record! {
    exported named data TeamProgressOptions {
        readonly min_interval_ms: f64 => "minIntervalMs", "Option::is_none";
        readonly max_interval_ms: f64 => "maxIntervalMs", "Option::is_none";
        readonly max_duration_ms: f64 => "maxDurationMs", "Option::is_none";
        readonly max_reports: f64 => "maxReports", "Option::is_none";
        readonly stalled_intervals: f64 => "stalledIntervals", "Option::is_none";
        #[doc = "Minimum inactivity before stalling; defaults to five minutes."]
        readonly stall_floor_ms: f64 => "stallFloorMs", "Option::is_none";
        readonly max_consecutive_failures: f64 => "maxConsecutiveFailures", "Option::is_none";
    }
}

literals! {
    #[doc = "Host cancellation only; settlement and scheduler reasons are runtime-owned."]
    exported named TeamProgressHostStopReason {
        Host => "host",
        RunEnded => "run-ended",
        Aborted => "aborted",
    }
}

literals! {
    exported named TeamProgressStopReason {
        Requested => "requested",
        Host => "host",
        Settled => "settled",
        RunEnded => "run-ended",
        Aborted => "aborted",
        Steered => "steered",
        Closed => "closed",
        MaxDuration => "max-duration",
        MaxReports => "max-reports",
        Stalled => "stalled",
        DeliveryFailed => "delivery-failed",
        Replaced => "replaced",
    }
}

record! {
    exported named data TeamProgressState {
        readonly active: bool => "active";
        readonly interval_ms: f64 => "intervalMs", "Option::is_none";
        readonly targets: ReadonlyArray<String> => "targets", "Option::is_none";
        readonly started_at: String => "startedAt", "Option::is_none";
        readonly reports_sent: f64 => "reportsSent";
        readonly next_at: String => "nextAt", "Option::is_none";
        readonly reason: TeamProgressStopReason => "reason", "Option::is_none";
    }
}

record! {
    exported named data TeamProgressMember extends [TeamMemberSnapshot] flatten [base: TeamMemberSnapshot] {
        readonly elapsed_ms: f64 => "elapsedMs";
        readonly tool_calls: f64 => "toolCalls";
        readonly last_tool: String => "lastTool", "Option::is_none";
        #[doc = "Only a path/file hint, capped at 120 characters; no arbitrary arguments/results."]
        readonly argument_hint: String => "argumentHint", "Option::is_none";
    }
}

literals! {
    internal inline TeamProgressEventTypeValue {
        TeamProgress => "team-progress",
    }
}

literals! {
    internal inline TeamProgressEventPhaseValue {
        Report => "report",
        Stopped => "stopped",
    }
}

record! {
    exported named data TeamProgressEvent {
        readonly r#type: TeamProgressEventTypeValue => "type";
        readonly team_id: String => "teamId";
        readonly lead: String => "lead";
        readonly schedule_id: f64 => "scheduleId";
        readonly phase: TeamProgressEventPhaseValue => "phase";
        readonly reason: TeamProgressStopReason => "reason", "Option::is_none";
        readonly occurred_at: String => "occurredAt";
        readonly elapsed_ms: f64 => "elapsedMs";
        readonly reports_sent: f64 => "reportsSent";
        readonly targets: ReadonlyArray<String> => "targets";
        readonly members: ReadonlyArray<TeamProgressMember> => "members";
        readonly text: String => "text";
    }
}

publish_schema! {
    emit {
        comment("User-facing progress is ephemeral host data, never model input.");
        link(type_only [[TeamMemberSnapshot]] from "./team-timeline.ts");
        item(TeamProgressOptions);
        item(TeamProgressHostStopReason);
        item(TeamProgressStopReason);
        item(TeamProgressState);
        item(TeamProgressMember);
        item(TeamProgressEvent);
    }
}
