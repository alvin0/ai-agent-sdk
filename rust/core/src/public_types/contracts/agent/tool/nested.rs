//! Core contract schema for `agent/tool/nested.ts`.

use crate::public_types::*;
schema_ref!(data GrantAllow [GrantAllow] => "GrantAllow");
projected_ref!(JsonObject => "JsonObject" = Obj);

literals! {
    internal inline ProgramGrantExposureValue {
        Both => "both",
        CodeOnly => "code-only",
    }
}

record! {
    #[doc = "What the host grants one program tool."]
    exported named data ProgramGrant {
        #[doc = "Tools the program may call, by name or tool source. Resolved once when the program starts."]
        readonly allow: GrantAllow => "allow";
        #[doc = "Hide allowed children from direct model calls when set to code-only."]
        readonly exposure: ProgramGrantExposureValue => "exposure", "Option::is_none";
        #[doc = "Hard cap on child requests, counted whether or not they spend budget."]
        readonly max_calls: f64 => "maxCalls";
    }
}

record! {
    #[doc = "Experimental: grant one program tool the right to call other tools."]
    #[doc = ""]
    #[doc = "Off unless a host passes one. The program tool must be exclusive (the"]
    #[doc = "default) and must not be `budgetExempt`; its children spend the turn's tool"]
    #[doc = "budget and never enter the model-visible history."]
    exported named data ExperimentalProgramGrant extends [ProgramGrant] flatten [base: ProgramGrant] {
        #[doc = "The program tool this grant belongs to."]
        readonly tool: String => "tool";
    }
}

literals! {
    internal inline NestedToolResultObject1SchemaValue {
        Validated => "validated",
        Unchecked => "unchecked",
    }
}

literals! {
    internal inline NestedToolResultObject1RetainRefusedValue {
        Closed => "closed",
        EntryTooLarge => "entry-too-large",
        StoreFull => "store-full",
    }
}

record! {
    internal inline data NestedToolResultObject1Shape {
        readonly ok: Bool<true> => "ok";
        readonly value: JsonValue => "value";
        readonly schema: NestedToolResultObject1SchemaValue => "schema";
        readonly handle: String => "handle", "Option::is_none";
        readonly retain_refused: NestedToolResultObject1RetainRefusedValue => "retainRefused", "Option::is_none";
    }
}

record! {
    internal inline data NestedToolResultObject2Shape {
        readonly ok: Bool<false> => "ok";
        readonly code: String => "code";
        readonly message: String => "message";
    }
}

union! {
    #[doc = "A child result as the program sees it: only the finalized, post-policy value."]
    exported named data NestedToolResult {
        Object1(Box<NestedToolResultObject1Shape>),
        Object2(Box<NestedToolResultObject2Shape>),
    }
}

literals! {
    internal inline NestedToolDescriptorOutputValue {
        Declared => "declared",
        Unsupported => "unsupported",
        Unknown => "unknown",
    }
}

record! {
    #[doc = "One granted tool as a program may discover it. Captured when the program starts."]
    exported named data NestedToolDescriptor {
        readonly name: String => "name";
        readonly description: String => "description";
        readonly parameters: Readonly<Record<String, Unknown>> => "parameters";
        #[doc = "`declared`: supported schema; `unsupported`: schema outside the subset; `unknown`: none."]
        readonly output: NestedToolDescriptorOutputValue => "output";
        readonly output_schema: JsonObject => "outputSchema", "Option::is_none";
    }
}

record! {
    #[doc = "What a program may ask for with a call."]
    exported named data NestedCallOptions {
        #[doc = "Keep the validated value for later programs in this turn; the result carries its handle."]
        readonly retain: bool => "retain", "Option::is_none";
    }
}

record! {
    internal inline data NestedLoadResultObject1ProvenanceShape {
        readonly tool_name: String => "toolName";
        readonly call_id: String => "callId";
        readonly parent_call_id: String => "parentCallId";
        readonly stored_at: f64 => "storedAt";
    }
}

record! {
    internal inline data NestedLoadResultObject1Shape {
        readonly ok: Bool<true> => "ok";
        readonly value: JsonValue => "value";
        readonly schema: NestedToolResultObject1SchemaValue => "schema";
        readonly provenance: NestedLoadResultObject1ProvenanceShape => "provenance";
    }
}

record! {
    internal inline data NestedLoadResultObject2Shape {
        readonly ok: Bool<false> => "ok";
        readonly code: String => "code";
        readonly message: String => "message";
    }
}

union! {
    #[doc = "A retained value read back through its handle."]
    exported named data NestedLoadResult {
        Object1(Box<NestedLoadResultObject1Shape>),
        Object2(Box<NestedLoadResultObject2Shape>),
    }
}

record! {
    #[doc = "The capability a program tool uses to call other tools."]
    exported named host NestedToolPort {
        method experimental_on_wait: JsFn<(Arg<symbols::Listener, JsFn<(Arg<symbols::Waiting, bool>,), Void>>,
            ), JsFn<(), Void>> => "experimentalOnWait", "Option::is_none";
        #[doc = "With `retain`, a successful result also carries `handle`, or"]
        #[doc = "`retainRefused` with the reason the store refused it."]
        method call: JsFn<(Arg<symbols::ToolName, String>, Arg<symbols::Args, JsonValue>,
            OptArg<symbols::Options, NestedCallOptions>,), Promise<NestedToolResult>> => "call";
        #[doc = "Read a value this program tool retained earlier in the same turn."]
        method load: JsFn<(Arg<symbols::Handle, String>,), NestedLoadResult> => "load";
        #[doc = "Drop a retained value before it expires."]
        method release: JsFn<(Arg<symbols::Handle, String>,), bool> => "release";
        #[doc = "The granted tools, in grant order, as they were when the program started."]
        method catalog: JsFn<(), ReadonlyArray<NestedToolDescriptor>> => "catalog";
    }
}

publish_schema! {
    emit {
        link(type_only [[JsonObject], [JsonValue]] from "../../primitives/index.ts");
        link(type_only [[ToolRunContext]] from "./definition.ts");
        section();
        binding([type GrantAllow] "");
        section();
        item(ProgramGrant);
        item(ExperimentalProgramGrant);
        section();
        item(NestedToolResult);
        item(NestedToolDescriptor);
        item(NestedCallOptions);
        item(NestedLoadResult);
        item(NestedToolPort);
    }
}
