//! Core contract schema for `agent/tool/output-budget/types.ts`.

use crate::public_types::*;

literals! {
    #[doc = "What happens to output that exceeds its budget."]
    #[doc = ""]
    #[doc = "- `auto` — spill when a store is mounted, otherwise truncate."]
    #[doc = "- `truncate` — always cut the middle; never needs a store."]
    #[doc = "- `spill` — save the full text and show a preview; falls back to truncating"]
    #[doc = "  when no store is mounted or the store fails, because losing the result"]
    #[doc = "  entirely is worse than shortening it."]
    exported named ToolOutputOverflowPolicy {
        Auto => "auto",
        Truncate => "truncate",
        Spill => "spill",
    }
}

record! {
    #[doc = "A saved copy of one oversized tool result."]
    exported named data SpillRecord {
        #[doc = "Opaque handle the retrieval tool resolves; also shown to the model."]
        readonly locator: String => "locator";
        #[doc = "Exact size of the saved text."]
        readonly bytes: f64 => "bytes";
        #[doc = "One sentence telling the model how to get the rest."]
        #[doc = ""]
        #[doc = "Written by the backend, because only it knows what the locator IS — a file"]
        #[doc = "a shell can grep, or a handle only the built-in retrieval tool resolves."]
        readonly retrieval: String => "retrieval";
    }
}

record! {
    #[doc = "A slice of a saved tool result."]
    exported named data SpillSlice {
        readonly text: String => "text";
        #[doc = "Total code points in the saved text, so a reader can page through it."]
        readonly total_chars: f64 => "totalChars";
        #[doc = "Where this slice starts."]
        readonly offset: f64 => "offset";
    }
}

record! {
    internal inline data SpillStoreSaveContextShape {
        readonly tool_name: String => "toolName";
        readonly call_id: String => "callId";
    }
}

union! {
    internal inline host SpillStoreSaveResultUnion {
        Promise(Promise<SpillRecord>),
        SpillRecord(Box<SpillRecord>),
    }
}

record! {
    internal inline data SpillStoreReadRangeShape {
        readonly offset: f64 => "offset";
        readonly limit: f64 => "limit";
    }
}

union! {
    internal inline data SpillStoreReadResultPromiseValueUnion {
        SpillSlice(Box<SpillSlice>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host SpillStoreReadResultUnion {
        Promise(Promise<SpillStoreReadResultPromiseValueUnion>),
        SpillSlice(Box<SpillSlice>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data SpillStoreSearchResultPromiseValueUnion {
        TypeOperator(ReadonlyArray<String>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host SpillStoreSearchResultUnion {
        Promise(Promise<SpillStoreSearchResultPromiseValueUnion>),
        TypeOperator(ReadonlyArray<String>),
        Undefined(Undefined),
    }
}

record! {
    #[doc = "Where oversized tool output goes when the policy spills it."]
    #[doc = ""]
    #[doc = "The port is deliberately tiny: core is a universal package and cannot open a"]
    #[doc = "file, so a host that wants durable spill implements this over its own"]
    #[doc = "storage. {@link createMemorySpillStore} covers the common case."]
    exported named host SpillStore {
        #[doc = "Save one oversized result."]
        #[doc = "@param text - The complete model-facing text."]
        #[doc = "@param context - What produced it, for naming and diagnostics."]
        #[doc = "@returns The locator the model can retrieve it by."]
        method save: JsFn<(Arg<symbols::Text, String>, Arg<symbols::Context, SpillStoreSaveContextShape>,),
            SpillStoreSaveResultUnion> => "save";
        #[doc = "Read part of a saved result."]
        #[doc = "@param locator - A locator returned by {@link SpillStore.save}."]
        #[doc = "@param range - Where to start and how much to read, in code points."]
        #[doc = "@returns The slice, or undefined when the locator is unknown or expired."]
        method read: JsFn<(Arg<symbols::Locator, String>, Arg<symbols::Range, SpillStoreReadRangeShape>,),
            SpillStoreReadResultUnion> => "read";
        #[doc = "Find matching lines in a saved result."]
        #[doc = "@param locator - A locator returned by {@link SpillStore.save}."]
        #[doc = "@param pattern - A regular expression source, matched per line."]
        #[doc = "@param limit - Maximum lines returned."]
        #[doc = "@returns Matching `line-number: text` entries, or undefined when unknown."]
        method search: JsFn<(Arg<symbols::Locator, String>, Arg<symbols::Pattern, String>,
            Arg<symbols::Limit, f64>,), SpillStoreSearchResultUnion> => "search";
    }
}

record! {
    #[doc = "Bounds for the built-in in-process store."]
    exported named data MemorySpillStoreLimits {
        #[doc = "Saved results kept before the oldest is evicted. Defaults to 64."]
        readonly max_entries: f64 => "maxEntries", "Option::is_none";
        #[doc = "Total characters kept across all entries. Defaults to 32,000,000."]
        readonly max_chars: f64 => "maxChars", "Option::is_none";
    }
}

publish_schema! {
    emit {
        item(ToolOutputOverflowPolicy);
        item(SpillRecord);
        item(SpillSlice);
        item(SpillStore);
        item(MemorySpillStoreLimits);
    }
}
