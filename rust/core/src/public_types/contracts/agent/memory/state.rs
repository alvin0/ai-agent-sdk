//! Core contract schema for `agent/memory/memory.ts`.

use crate::public_types::*;

literals! {
    exported named AgentMemoryKind {
        Objective => "objective",
        Constraint => "constraint",
        Decision => "decision",
        Fact => "fact",
        Progress => "progress",
        NextStep => "next-step",
    }
}

record! {
    exported named data AgentMemorySeed {
        readonly id: String => "id", "Option::is_none";
        readonly kind: AgentMemoryKind => "kind";
        readonly content: String => "content";
    }
}

record! {
    exported named data AgentMemoryItem {
        readonly id: String => "id";
        readonly kind: AgentMemoryKind => "kind";
        readonly content: String => "content";
        readonly created_at: String => "createdAt";
        readonly updated_at: String => "updatedAt";
    }
}

record! {
    exported named data AgentMemorySnapshot {
        readonly version: Int<1> => "version";
        readonly items: ReadonlyArray<AgentMemoryItem> => "items";
        #[doc = "The application supplied the reserved original-objective record."]
        readonly explicit_original_objective: Bool<true> => "explicitOriginalObjective", "Option::is_none";
    }
}

record! {
    exported named data AgentMemoryConfigInput {
        #[doc = "Pin the first real user message as the original objective. Defaults to true."]
        readonly auto_capture_objective: bool => "autoCaptureObjective", "Option::is_none";
        #[doc = "Maximum rendered memory characters injected into every model request. Defaults to 12,000."]
        readonly max_injected_chars: f64 => "maxInjectedChars", "Option::is_none";
        #[doc = "Maximum retained memory records. Defaults to 1,024."]
        readonly max_items: f64 => "maxItems", "Option::is_none";
        #[doc = "Maximum characters retained by one record. Defaults to 65,536."]
        readonly max_item_chars: f64 => "maxItemChars", "Option::is_none";
        #[doc = "Maximum cumulative retained content characters. Defaults to 1 MiB."]
        readonly max_stored_chars: f64 => "maxStoredChars", "Option::is_none";
        readonly seed: ReadonlyArray<AgentMemorySeed> => "seed", "Option::is_none";
    }
}

record! {
    exported named data AgentMemoryConfig {
        readonly auto_capture_objective: bool => "autoCaptureObjective";
        readonly max_injected_chars: f64 => "maxInjectedChars";
        readonly max_items: f64 => "maxItems";
        readonly max_item_chars: f64 => "maxItemChars";
        readonly max_stored_chars: f64 => "maxStoredChars";
        readonly seed: ReadonlyArray<AgentMemorySeed> => "seed";
    }
}

publish_schema! {
    emit {
        binding([type MemoryRecords] "");
        section();
        link(type_only [[UserMessage]] from "../../message/index.ts");
        section();
        item(AgentMemoryKind);
        item(AgentMemorySeed);
        item(AgentMemoryItem);
        item(AgentMemorySnapshot);
        item(AgentMemoryConfigInput);
        item(AgentMemoryConfig);
    }
}
