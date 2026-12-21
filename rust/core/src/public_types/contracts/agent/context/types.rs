//! Core contract schema for `agent/context/types.ts`.

use crate::public_types::*;

record! {
    #[doc = "What one context section currently wants the model to read."]
    exported named data ContextSectionState {
        #[doc = "Change key for this content."]
        #[doc = ""]
        #[doc = "Equal to the live node's revision means no rewrite and no token cost. Any"]
        #[doc = "other value replaces the live node. A content digest is the usual choice;"]
        #[doc = "a monotonic counter works when the producer already tracks versions."]
        readonly revision: String => "revision";
        #[doc = "Exact model-facing text. The loop never trims, wraps, or rewrites it."]
        readonly text: String => "text";
    }
}

record! {
    #[doc = "One tool call committed since the previous resolve."]
    exported named data ContextToolTouch {
        readonly tool_name: String => "toolName";
        #[doc = "Verbatim provider arguments; a section parses only what it recognizes."]
        readonly raw_arguments: String => "rawArguments";
        #[doc = "Whether the call ended in a tool failure."]
        readonly failed: bool => "failed";
    }
}

union! {
    internal inline data ContextSectionResolveInputCurrentUnion {
        ContextSectionState(Box<ContextSectionState>),
        Undefined(Undefined),
    }
}

record! {
    exported named host ContextSectionResolveInput {
        readonly signal: AbortSignal => "signal";
        #[doc = "0 before the first model round of the turn, then one per completed step."]
        readonly step: f64 => "step";
        #[doc = "Tool calls committed since the previous resolve, in model order."]
        readonly touches: ReadonlyArray<ContextToolTouch> => "touches";
        #[doc = "The state currently on the model surface, when this section has one."]
        readonly current: ContextSectionResolveInputCurrentUnion => "current";
        #[doc = "Who is asking, so a section instance shared by several agents can keep its"]
        #[doc = "state apart."]
        #[doc = ""]
        #[doc = "One section object is routinely mounted on a definition that many sessions"]
        #[doc = "instantiate — every member of a team, every worker cloned from a lead — and"]
        #[doc = "those sessions run concurrently. A section that accumulates anything across"]
        #[doc = "steps must key that state by this scope, or one agent's discoveries leak"]
        #[doc = "into another's context. Both fields are absent for a bare `runTurn` that"]
        #[doc = "was given no trace identity."]
        readonly scope: ContextSectionScope => "scope";
    }
}

record! {
    #[doc = "Stable identity of the conversation a resolve belongs to."]
    exported named data ContextSectionScope {
        readonly agent_id: String as Either<String, Undefined> => "agentId", "Option::is_none", required;
        readonly conversation_id: String as Either<String, Undefined> => "conversationId", "Option::is_none", required;
    }
}

union! {
    internal inline data ContextSectionResolveResultPromiseValueUnion {
        ContextSectionState(Box<ContextSectionState>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host ContextSectionResolveResultUnion {
        ContextSectionState(Box<ContextSectionState>),
        Undefined(Undefined),
        Promise(Promise<ContextSectionResolveResultPromiseValueUnion>),
    }
}

record! {
    #[doc = "A recomputed block of model-visible context."]
    #[doc = ""]
    #[doc = "```ts"]
    #[doc = "const clock = defineContextSection({"]
    #[doc = "  id: 'wall-clock',"]
    #[doc = "  resolve() {"]
    #[doc = "    const text = `Current time: ${new Date().toISOString()}`"]
    #[doc = "    return { revision: text, text }"]
    #[doc = "  },"]
    #[doc = "})"]
    #[doc = "```"]
    exported named host ContextSection {
        #[doc = "Kebab-case identity, unique within one turn."]
        readonly id: String => "id";
        #[doc = "Recompute this section."]
        #[doc = ""]
        #[doc = "Return the same revision to leave the surface untouched, a new state to"]
        #[doc = "replace it, or `undefined` to retract the section entirely."]
        method resolve: JsFn<(Arg<symbols::Input, ContextSectionResolveInput>,),
            ContextSectionResolveResultUnion> => "resolve";
        #[doc = "Replaces the live node when a section that had one retracts."]
        #[doc = ""]
        #[doc = "The loop cannot delete a surface node, so a retraction becomes a short"]
        #[doc = "message saying the earlier text no longer applies. Defaults to a generic"]
        #[doc = "line naming the section id."]
        readonly retraction_text: String => "retractionText", "Option::is_none";
    }
}

publish_schema! {
    emit {
        comment("Turn-scoped model-visible context sections.", "",
            "A section owns at most one live node on the model surface and is recomputed",
            "before every model round. Unchanged sections cost nothing: the loop compares",
            "the returned {@link ContextSectionState.revision} against the live node and",
            "writes only on a difference. A changed section *replaces* its own node rather",
            "than appending beside it, so the model never reads two versions of the same",
            "context at once.", "",
            "Nothing here touches a filesystem, a clock, or a network. A section is a",
            "pure recompute callback; where its content comes from is the host's concern.", "",
            "@module ai-agent-sdk/core/agent/context/types");
        item(ContextSectionState);
        item(ContextToolTouch);
        item(ContextSectionResolveInput);
        item(ContextSectionScope);
        item(ContextSection);
    }
}
