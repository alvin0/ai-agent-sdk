literals! {
    exported named TeamWakeReason {
        Settlement => "settlement",
        Synthesis => "synthesis",
        Steering => "steering",
        Message => "message",
        Host => "host",
    }
}

literals! {
    exported named TeamSettlementStatus {
        Completed => "completed",
        Failed => "failed",
        Timeout => "timeout",
        Cancelled => "cancelled",
    }
}

literals! {
    internal inline TeamActivationSourceInitialValue {
        Initial => "initial",
    }
}

literals! {
    internal inline TeamActivationSourceFollowUpValue {
        FollowUp => "follow-up",
    }
}

union! {
    internal inline data TeamActivationSourceUnion {
        TeamWakeReason(Box<TeamWakeReason>),
        Initial(TeamActivationSourceInitialValue),
        FollowUp(TeamActivationSourceFollowUpValue),
    }
}

record! {
    exported named data TeamActivation {
        readonly source: TeamActivationSourceUnion => "source";
        readonly sender: String => "sender", "Option::is_none";
    }
}

literals! {
    exported named TeamSpawnRejection {
        Capacity => "capacity",
        Duplicate => "duplicate",
        Invalid => "invalid",
        Aborted => "aborted",
        Setup => "setup",
    }
}

literals! {
    internal inline TeamTimelineDataSpawnRequestedKindValue {
        SpawnRequested => "spawn-requested",
    }
}

literals! {
    internal inline TeamTimelineDataSpawnRequestedContextValue {
        Fresh => "fresh",
        Fork => "fork",
    }
}

record! {
    internal inline data TeamTimelineDataSpawnRequestedShape {
        readonly kind: TeamTimelineDataSpawnRequestedKindValue => "kind";
        readonly member: String => "member";
        readonly context: TeamTimelineDataSpawnRequestedContextValue => "context";
    }
}

literals! {
    internal inline TeamTimelineDataSpawnAcceptedKindValue {
        SpawnAccepted => "spawn-accepted",
    }
}

record! {
    internal inline data TeamTimelineDataSpawnAcceptedShape {
        readonly kind: TeamTimelineDataSpawnAcceptedKindValue => "kind";
        readonly member: String => "member";
    }
}

literals! {
    internal inline TeamTimelineDataSpawnRejectedKindValue {
        SpawnRejected => "spawn-rejected",
    }
}

record! {
    internal inline data TeamTimelineDataSpawnRejectedShape {
        readonly kind: TeamTimelineDataSpawnRejectedKindValue => "kind";
        readonly member: String => "member";
        readonly reason: TeamSpawnRejection => "reason";
        readonly code: String => "code";
        readonly busy: f64 => "busy";
        readonly preparing: f64 => "preparing";
        readonly limit: f64 => "limit";
    }
}

literals! {
    internal inline TeamTimelineDataSpawnFailedKindValue {
        SpawnFailed => "spawn-failed",
    }
}

literals! {
    internal inline TeamTimelineDataSpawnFailedReasonValue {
        Setup => "setup",
    }
}

record! {
    internal inline data TeamTimelineDataSpawnFailedShape {
        readonly kind: TeamTimelineDataSpawnFailedKindValue => "kind";
        readonly member: String => "member";
        readonly reason: TeamTimelineDataSpawnFailedReasonValue => "reason";
        readonly code: String => "code";
    }
}

literals! {
    internal inline TeamTimelineDataMemberReleasedKindValue {
        SlotReleased => "slot-released",
        MemberClosed => "member-closed",
    }
}

record! {
    internal inline data TeamTimelineDataMemberReleasedShape {
        readonly kind: TeamTimelineDataMemberReleasedKindValue => "kind";
        readonly member: String => "member";
    }
}

literals! {
    internal inline TeamTimelineDataTeamReturnedKindValue {
        LeadReturned => "lead-returned",
        TeamJoined => "team-joined",
    }
}

record! {
    internal inline data TeamTimelineDataTeamReturnedShape {
        readonly kind: TeamTimelineDataTeamReturnedKindValue => "kind";
        readonly member: String => "member";
        readonly busy: f64 => "busy";
        readonly preparing: f64 => "preparing";
    }
}
