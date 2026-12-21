//! Core contract schema for `agent/history/image-retention-storage.ts`.

use crate::public_types::contracts::agent::history::types::HistoryEntry;
use crate::public_types::contracts::agent::history::types::HistoryEvent;
use crate::public_types::*;

record! {
    exported named data StoredImageUpdate {
        readonly seq: f64 => "seq";
        readonly entry: HistoryEntry => "entry";
    }
}

record! {
    exported named data StoredPrunePlan {
        readonly updates: ReadonlyArray<StoredImageUpdate> => "updates";
        readonly pruned_images: f64 => "prunedImages";
        readonly bytes_saved: f64 => "bytesSaved";
        readonly stored_byte_delta: f64 => "storedByteDelta";
    }
}

record! {
    exported named data RetentionPlan extends [StoredPrunePlan] flatten [base: StoredPrunePlan] {
        readonly events: Vec<HistoryEvent> => "events";
        readonly new_images_pruned: f64 => "newImagesPruned";
        readonly new_bytes_saved: f64 => "newBytesSaved";
    }
}

publish_schema! {
    emit_history_imports {
        link(type_only [[HistoryEntry], [HistoryEvent], [ResolvedHistoryLimits]] from "./types.ts");
    }
}

publish_schema! {
    emit_retention_imports {
        link(type_only [[ImageRetentionMetrics], [ResolvedImageRetentionOptions]] from "./image-retention.ts");
    }
}

publish_schema! {
    emit_types {
        item(StoredImageUpdate);
        item(StoredPrunePlan);
        item(RetentionPlan);
    }
}
