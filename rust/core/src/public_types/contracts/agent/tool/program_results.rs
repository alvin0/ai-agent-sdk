//! Core contract schema for `agent/tool/program-results.ts`.

use crate::public_types::contracts::agent::tool::definition::ToolDefinition;
use crate::public_types::*;

record! {
    exported named data ProgramResultLimits {
        readonly ttl_ms: f64 => "ttlMs";
        readonly max_entries: f64 => "maxEntries";
        readonly max_entry_bytes: f64 => "maxEntryBytes";
        readonly max_total_bytes: f64 => "maxTotalBytes";
    }
}

record! {
    #[doc = "Host-recorded origin of a retained tool result."]
    exported named data ProgramResultProvenance {
        readonly tool_name: String => "toolName";
        readonly call_id: String => "callId";
        readonly parent_call_id: String => "parentCallId";
        readonly stored_at: f64 => "storedAt";
    }
}

literals! {
    internal inline ProgramResultLoadFoundKindValue {
        Found => "found",
    }
}

literals! {
    internal inline ProgramResultLoadFoundSchemaValue {
        Validated => "validated",
        Unchecked => "unchecked",
    }
}

record! {
    internal inline data ProgramResultLoadFoundShape {
        readonly kind: ProgramResultLoadFoundKindValue => "kind";
        readonly value: JsonValue => "value";
        readonly schema: ProgramResultLoadFoundSchemaValue => "schema";
        readonly provenance: ProgramResultProvenance => "provenance";
    }
}

literals! {
    internal inline ProgramResultLoadUnavailableKindValue {
        Unavailable => "unavailable",
    }
}

literals! {
    internal inline ProgramResultLoadUnavailableReasonValue {
        Unknown => "unknown",
        Expired => "expired",
        Closed => "closed",
        Stale => "stale",
    }
}

record! {
    internal inline data ProgramResultLoadUnavailableShape {
        readonly kind: ProgramResultLoadUnavailableKindValue => "kind";
        readonly reason: ProgramResultLoadUnavailableReasonValue => "reason";
    }
}

union! {
    exported named data ProgramResultLoad {
        Found(Box<ProgramResultLoadFoundShape>),
        Unavailable(Box<ProgramResultLoadUnavailableShape>),
    }
}

literals! {
    internal inline SaveInputProvenanceArgument2Value {
        StoredAt => "storedAt",
    }
}

record! {
    internal inline host SaveInputShape {
        readonly owner: String => "owner";
        readonly value: JsonValue => "value";
        readonly definition: Bare<ToolDefinition, symbols::ToolDefinition> => "definition";
        readonly schema: ProgramResultLoadFoundSchemaValue => "schema";
        readonly provenance: Omit<ProgramResultProvenance, SaveInputProvenanceArgument2Value> => "provenance";
    }
}

alias! {
    internal SaveInput = SaveInputShape;
}

record! {
    internal inline data SaveResultObject1Shape {
        readonly handle: String => "handle";
    }
}

literals! {
    internal inline SaveResultObject2RefusedValue {
        Closed => "closed",
        EntryTooLarge => "entry-too-large",
        StoreFull => "store-full",
    }
}

record! {
    internal inline data SaveResultObject2Shape {
        readonly refused: SaveResultObject2RefusedValue => "refused";
    }
}

union! {
    internal named data SaveResult {
        Object1(Box<SaveResultObject1Shape>),
        Object2(Box<SaveResultObject2Shape>),
    }
}

publish_schema! {
    emit {
        link(type_only [[JsonValue]] from "../../primitives/index.ts");
        section();
        link(type_only [[ToolDefinition]] from "./definition.ts");
        item(ProgramResultLimits);
        section();
        item(ProgramResultProvenance);
        item(ProgramResultLoad);
        item(SaveInput);
        item(SaveResult);
    }
}
