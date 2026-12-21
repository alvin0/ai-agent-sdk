//! Core contract schema for `internal/rust-runtime/history.ts`.

use crate::public_types::*;
projected_ref!(ByteArray => "Uint8Array" = Vec<u8>);
schema_ref!(host Uint32Array => "Uint32Array");
schema_ref!(host Float64Array => "Float64Array");
schema_ref!(host Uint16Array => "Uint16Array");

record! {
    exported named host HistoryJournal {
        method commit: JsFn<(Arg<symbols::Replacements, ByteArray>, Arg<symbols::StoredBytes, f64>,), Void> => "commit";
        method length: JsFn<(), f64> => "length";
        method payload_slots: JsFn<(), Uint32Array> => "payloadSlots";
        method generation: JsFn<(), f64> => "generation";
        method stored_bytes: JsFn<(), f64> => "storedBytes";
        method subtract_bytes: JsFn<(Arg<symbols::Delta, f64>,), Void> => "subtractBytes";
        method reset_images: JsFn<(), Void> => "resetImages";
        method add_images: JsFn<(Arg<symbols::First, f64>, Arg<symbols::Counts, Uint32Array>,
            Arg<symbols::Persist, bool>,), Void> => "addImages";
        method stored_image_plan: JsFn<(Arg<symbols::Count, f64>,), Uint32Array> => "storedImagePlan";
        method remove_images: JsFn<(Arg<symbols::Count, f64>,), Void> => "removeImages";
        method retain_metrics: JsFn<(Arg<symbols::Persisted, bool>, Arg<symbols::Count, f64>,
            Arg<symbols::Bytes, f64>,), Void> => "retainMetrics";
        method image_metrics: JsFn<(), Float64Array> => "imageMetrics";
    }
}

record! {
    exported named host HistoryIndex {
        method fork: JsFn<(), HistoryIndex> => "fork";
        method compaction_step: JsFn<(Arg<symbols::Handle, f64>, Arg<symbols::Operation, f64>,
            Arg<symbols::Flags, f64>,), f64> => "compactionStep", "Option::is_none";
        method compaction_guard: JsFn<(Arg<symbols::Id, Uint16Array>, Arg<symbols::Action, f64>,), f64> =>
            "compactionGuard";
        method record_compaction: JsFn<(Arg<symbols::Id, Uint16Array>, Arg<symbols::Action, f64>,), Void> =>
            "recordCompaction";
        method compaction_outcome: JsFn<(Arg<symbols::Id, Uint16Array>, Arg<symbols::Flags, f64>,), f64> =>
            "compactionOutcome";
        method first_invisible: JsFn<(Arg<symbols::Targets, Uint32Array>, Arg<symbols::SkipZero, bool>,),
            f64> => "firstInvisible";
        method has_visible_in_range: JsFn<(Arg<symbols::From, f64>, Arg<symbols::To, f64>,), bool> =>
            "hasVisibleInRange";
        method remove_range: JsFn<(Arg<symbols::From, f64>, Arg<symbols::To, f64>,), Void> => "removeRange";
        method remove_targets: JsFn<(Arg<symbols::Targets, Uint32Array>,), Void> => "removeTargets";
        method record_message: JsFn<(Arg<symbols::Seq, f64>,), Void> => "recordMessage";
        method record_messages: JsFn<(Arg<symbols::Seqs, Uint32Array>,), Void> => "recordMessages", "Option::is_none";
        method record_message_triple: JsFn<(Arg<symbols::First, f64>, Arg<symbols::Second, f64>,
            Arg<symbols::Third, f64>,), Void> => "recordMessageTriple", "Option::is_none";
        method record_user_input_range: JsFn<(Arg<symbols::Start, f64>, Arg<symbols::Sources, String>,
            Arg<symbols::Cutoff, f64>,), bool> => "recordUserInputRange", "Option::is_none";
        method task_changed_since: JsFn<(Arg<symbols::Seq, f64>,), bool> => "taskChangedSince", "Option::is_none";
        method record_terminal_input_range: JsFn<(Arg<symbols::Start, f64>, Arg<symbols::Sources, String>,
            Arg<symbols::CompletePrefix, bool>,), f64> => "recordTerminalInputRange", "Option::is_none";
        method terminal_input_state: JsFn<(Arg<symbols::CompletePrefix, bool>,), f64> =>
            "terminalInputState", "Option::is_none";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

record! {
    exported named host HistoryBindings {
        readonly history_journal: Constructor<(), HistoryJournal> => "HistoryJournal";
        method history_check_bytes: JsFn<(Arg<symbols::Sizes, Float64Array>, Arg<symbols::Total, f64>,
            Arg<symbols::MaxEntryBytes, f64>, Arg<symbols::MaxBytes, f64>,), Float64Array> => "historyCheckBytes";
        readonly history_index: Constructor<(), HistoryIndex> => "HistoryIndex";
        method validate_history_metadata: JsFn<(Arg<symbols::Phase, f64>, Arg<symbols::Facts, Float64Array>,
            ), f64> => "validateHistoryMetadata";
        method validate_history_tool_fields: JsFn<(Arg<symbols::Phase, f64>, Arg<symbols::Flags, f64>,
            Arg<symbols::Value, f64>,), f64> => "validateHistoryToolFields", "Option::is_none";
        method validate_history_prune_fields: JsFn<(Arg<symbols::Original, f64>, Arg<symbols::Seq, f64>,
            Arg<symbols::Before, f64>, Arg<symbols::After, f64>,), f64> => "validateHistoryPruneFields",
            "Option::is_none";
        method validate_history_end_fields: JsFn<(Arg<symbols::Threshold, f64>, Arg<symbols::NonCompactable,
            f64>, Arg<symbols::Backoff, f64>, Arg<symbols::Cooldown, f64>,), f64> =>
            "validateHistoryEndFields", "Option::is_none";
        method project_history_replay: JsFn<(Arg<symbols::Words, Float64Array>,), Uint32Array> =>
            "projectHistoryReplay", "Option::is_none";
        method project_history_replay_text: JsFn<(Arg<symbols::Words, String>,), String> =>
            "projectHistoryReplayText", "Option::is_none";
        method project_history_indexes: JsFn<(Arg<symbols::EntryCount, f64>, Arg<symbols::Codes, Uint32Array>,
            ), Uint32Array> => "projectHistoryIndexes";
        method project_history_indexes_text: JsFn<(Arg<symbols::EntryCount, f64>, Arg<symbols::Codes, String>,
            ), Uint32Array> => "projectHistoryIndexesText", "Option::is_none";
        method plan_history_tool_pairing: JsFn<(Arg<symbols::Words, Uint32Array>,), Uint32Array> =>
            "planHistoryToolPairing";
        method plan_history_tool_pairing_text: JsFn<(Arg<symbols::Words, String>,), Uint32Array> =>
            "planHistoryToolPairingText", "Option::is_none";
    }
}

publish_schema! {
    emit {
        item(HistoryJournal);
        item(HistoryIndex);
        item(HistoryBindings);
    }
}
