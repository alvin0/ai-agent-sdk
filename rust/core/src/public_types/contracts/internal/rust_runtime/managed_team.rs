//! Core contract schema for `internal/rust-runtime/managed-team.ts`.

use crate::public_types::*;
schema_ref!(host Uint32Array => "Uint32Array");

record! {
    exported named host TeamOrderedSlots {
        method allocate: JsFn<(), f64> => "allocate";
        method clear: JsFn<(), Void> => "clear";
        method insert: JsFn<(Arg<symbols::Slot, f64>,), Void> => "insert";
        method retain: JsFn<(Arg<symbols::Slot, f64>, Arg<symbols::Limit, f64>,), f64> => "retain";
        method remove: JsFn<(Arg<symbols::Slot, f64>,), bool> => "remove";
        method slots: JsFn<(), Uint32Array> => "slots";
        method drain: JsFn<(Arg<symbols::Limit, f64>,), Uint32Array> => "drain";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

record! {
    exported named host ManagedSpawnOrder {
        method enqueue: JsFn<(), f64> => "enqueue";
        method cancel: JsFn<(Arg<symbols::Id, f64>,), bool> => "cancel";
        method shift: JsFn<(Arg<symbols::Free, f64>,), f64> => "shift";
    }
}

record! {
    exported named host ManagedBatchState {
        method assign: JsFn<(Arg<symbols::Slot, f64>,), Void> => "assign";
        method update: JsFn<(Arg<symbols::Slot, f64>, Arg<symbols::Status, f64>, Arg<symbols::Usable, bool>,
            ), bool> => "update";
        method view: JsFn<(), Uint32Array> => "view";
    }
}

record! {
    exported named host TeamRosterState {
        method apply: JsFn<(Arg<symbols::Command, String>,), String> => "apply";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

record! {
    exported named host ManagedTeamBindings {
        readonly team_roster_state: Constructor<(Arg<symbols::Id, String>, Arg<symbols::Limit, f64>,),
            TeamRosterState> => "TeamRosterState";
        method managed_dependencies_ready: JsFn<(Arg<symbols::Count, f64>, Arg<symbols::Read,
            JsFn<(Arg<symbols::Index, f64>, Arg<symbols::Fact, f64>,), f64>>,), bool> => "managedDependenciesReady";
        method managed_dependent_release_plan: JsFn<(Arg<symbols::Count, f64>, Arg<symbols::Read,
            JsFn<(Arg<symbols::Index, f64>, Arg<symbols::Fact, f64>,), f64>>,), Uint32Array> =>
            "managedDependentReleasePlan";
        readonly team_ordered_slots: Constructor<(), TeamOrderedSlots> => "TeamOrderedSlots";
        readonly managed_spawn_order: Constructor<(), ManagedSpawnOrder> => "ManagedSpawnOrder";
        readonly managed_batch_state: Constructor<(), ManagedBatchState> => "ManagedBatchState";
    }
}

publish_schema! {
    emit {
        item(TeamOrderedSlots);
        item(ManagedSpawnOrder);
        item(ManagedBatchState);
        item(TeamRosterState);
        item(ManagedTeamBindings);
    }
}
