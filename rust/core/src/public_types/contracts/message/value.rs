//! Core contract schema for `message/message.ts`.

use crate::public_types::ContentBlock;
use crate::public_types::ToolResultBlock;
use crate::public_types::*;
schema_ref!(brand ToolCallId [ToolCallId] => "ToolCallId");
schema_ref!(brand MessageId [MessageId] => "MessageId");

record! {
    #[doc = "Provider/model identity and adapter-private replay data for an assistant message."]
    exported named data AssistantProvenance {
        #[doc = "Provider route that produced the message."]
        mutable provider: String => "provider";
        #[doc = "Model id that produced the message."]
        mutable model: String => "model";
        #[doc = "Lossless-JSON adapter state needed to replay the provider response."]
        #[doc = ""]
        #[doc = "Exposed to an adapter only when that same adapter instance owns both this"]
        #[doc = "historical route and the route being called, because one provider's opaque"]
        #[doc = "state is meaningless  Eand possibly rejected  Eat another's endpoint."]
        mutable replay_state: Unknown => "replayState", "Option::is_none";
    }
}

literals! {
    internal inline ModelMessageSourceKindValue {
        Model => "model",
    }
}

record! {
    #[doc = "Source of an assistant message produced by a routed model."]
    exported named data ModelMessageSource extends [AssistantProvenance] flatten [base: AssistantProvenance] {
        mutable kind: ModelMessageSourceKindValue => "kind";
    }
}

literals! {
    internal inline ToolMessageSourceKindValue {
        Tool => "tool",
    }
}

record! {
    #[doc = "Source of a message carrying one tool result."]
    exported named data ToolMessageSource {
        mutable kind: ToolMessageSourceKindValue => "kind";
        mutable call_id: ToolCallId => "callId";
    }
}

literals! {
    internal inline AgentMessageSourceKindValue {
        AgentMessage => "agent-message",
    }
}

record! {
    #[doc = "Source of a user-role message sent by another long-lived agent session."]
    exported named data AgentMessageSource {
        readonly kind: AgentMessageSourceKindValue => "kind";
        readonly team_id: String => "teamId";
        readonly message_id: String => "messageId";
        readonly sender: String => "sender";
        readonly sender_agent_id: String => "senderAgentId";
    }
}

literals! {
    internal inline A2AMessageSourceKindValue {
        A2aMessage => "a2a-message",
    }
}

record! {
    #[doc = "Source of a message received from an interoperable A2A protocol peer."]
    exported named data A2AMessageSource {
        readonly kind: A2AMessageSourceKindValue => "kind";
        readonly context_id: String => "contextId";
        readonly message_id: String => "messageId";
        readonly task_id: String => "taskId", "Option::is_none";
    }
}

literals! {
    internal inline MessageSourceMapUserKindValue {
        User => "user",
    }
}

record! {
    internal inline data MessageSourceMapUserShape {
        mutable kind: MessageSourceMapUserKindValue => "kind";
    }
}

literals! {
    internal inline MessageSourceMapAppKindValue {
        App => "app",
    }
}

record! {
    internal inline data MessageSourceMapAppShape {
        mutable kind: MessageSourceMapAppKindValue => "kind";
        mutable producer: String => "producer";
    }
}

record! {
    #[doc = "Merge-extensible record of where a message came from. Widen by declaration"]
    #[doc = "merging; switch on `kind` and fall through unknowns."]
    exported named data MessageSourceMap {
        #[doc = "Typed or supplied by the end user."]
        mutable user: MessageSourceMapUserShape => "user";
        #[doc = "Injected by the application rather than the user (assembled context, notices)."]
        mutable app: MessageSourceMapAppShape => "app";
        #[doc = "Produced by a model through a provider route."]
        mutable model: ModelMessageSource => "model";
        #[doc = "The result of one tool call."]
        mutable tool: ToolMessageSource => "tool";
        #[doc = "Attributed context delivered through the in-process A2A control plane."]
        quoted agent_message: AgentMessageSource => "agent-message";
        #[doc = "Input received through an A2A protocol server transport."]
        quoted a2a_message: A2AMessageSource => "a2a-message";
    }
}

union! {
    #[doc = "Any known message source."]
    exported named data MessageSource fallback [Other(DataRef<symbols::MessageSource>) as Obj] as
        Index<MessageSourceMap, KeyOf<MessageSourceMap>> {
        User(Box<MessageSourceMapUserShape>),
        App(Box<MessageSourceMapAppShape>),
        Model(Box<ModelMessageSource>),
        Tool(Box<ToolMessageSource>),
        AgentMessage(Box<AgentMessageSource>),
        A2aMessage(Box<A2AMessageSource>),
    }
}

literals! {
    internal inline MessageRoleValue {
        System => "system",
        User => "user",
        Assistant => "assistant",
    }
}

record! {
    #[doc = "One immutable message, shared by history, requests, and consumers."]
    exported named data Message {
        #[doc = "Stable identity, preserved across every representation boundary."]
        readonly id: MessageId => "id";
        #[doc = "Provider-neutral conversation role."]
        readonly role: MessageRoleValue => "role";
        #[doc = "The exact model-facing blocks."]
        readonly content: ReadonlyArray<ContentBlock> => "content";
        #[doc = "Who produced this message."]
        readonly source: MessageSource => "source";
    }
}

record! {
    internal inline data UserMessageBaseFields {
        #[doc = "Stable identity, preserved across every representation boundary."]
        readonly id: MessageId => "id";
        #[doc = "The exact model-facing blocks."]
        readonly content: ReadonlyArray<ContentBlock> => "content";
        #[doc = "Who produced this message."]
        readonly source: MessageSource => "source";
    }
}

record! {
    #[doc = "A user-role message."]
    exported named data UserMessage extends [Message] flatten [base: UserMessageBaseFields] {
        readonly role: MessageSourceMapUserKindValue => "role";
    }
}

record! {
    internal inline data AssistantMessageBaseFields {
        #[doc = "Stable identity, preserved across every representation boundary."]
        readonly id: MessageId => "id";
        #[doc = "The exact model-facing blocks."]
        readonly content: ReadonlyArray<ContentBlock> => "content";
    }
}

literals! {
    internal inline AssistantMessageRoleValue {
        Assistant => "assistant",
    }
}

record! {
    #[doc = "A model-produced assistant message."]
    exported named data AssistantMessage extends [Message] flatten [base: AssistantMessageBaseFields] {
        readonly role: AssistantMessageRoleValue => "role";
        readonly source: ModelMessageSource => "source";
    }
}

record! {
    internal inline data ToolResultMessageBaseFields {
        #[doc = "Stable identity, preserved across every representation boundary."]
        readonly id: MessageId => "id";
    }
}

record! {
    #[doc = "A tool result, carried as a user-role message with a single tool-result block."]
    exported named data ToolResultMessage extends [Message] flatten [base: ToolResultMessageBaseFields] {
        readonly role: MessageSourceMapUserKindValue => "role";
        readonly content: Tuple<(ToolResultBlock,), true> => "content";
        readonly source: ToolMessageSource => "source";
    }
}

literals! {
    internal inline NewMessageArgument2Value {
        Id => "id",
    }
}

record! {
    internal inline data NewMessageFields {
        #[doc = "Who produced this message."]
        readonly source: MessageSource => "source";
        #[doc = "Provider-neutral conversation role."]
        readonly role: MessageRoleValue => "role";
        #[doc = "The exact model-facing blocks."]
        readonly content: ReadonlyArray<ContentBlock> => "content";
    }
}

alias! {
    internal NewMessage = NewMessageFields as Omit<Message, NewMessageArgument2Value>;
}

literals! {
    internal inline NewUserMessageArgument2Value {
        Id => "id",
        Role => "role",
    }
}

record! {
    internal inline data NewUserMessageFields {
        #[doc = "Who produced this message."]
        readonly source: MessageSource => "source";
        #[doc = "The exact model-facing blocks."]
        readonly content: ReadonlyArray<ContentBlock> => "content";
    }
}

alias! {
    internal NewUserMessage = NewUserMessageFields as Omit<UserMessage, NewUserMessageArgument2Value>;
}

literals! {
    internal inline NewAssistantMessagePart1Argument2Value {
        Id => "id",
        Role => "role",
        Source => "source",
    }
}

literals! {
    internal inline NewAssistantMessagePart2SourcePart1Argument2Value {
        Kind => "kind",
    }
}

record! {
    internal inline data NewAssistantMessagePart2SourcePart2Shape {
        readonly kind: Never => "kind", "Option::is_none";
    }
}

record! {
    internal inline data NewAssistantMessagePart2Shape {
        readonly source: And<Omit<ModelMessageSource, NewAssistantMessagePart2SourcePart1Argument2Value>,
            NewAssistantMessagePart2SourcePart2Shape> => "source";
    }
}

record! {
    internal inline data NewAssistantMessageFields {
        #[doc = "The exact model-facing blocks."]
        readonly content: ReadonlyArray<ContentBlock> => "content";
        readonly source: And<Omit<ModelMessageSource, NewAssistantMessagePart2SourcePart1Argument2Value>,
            NewAssistantMessagePart2SourcePart2Shape> => "source";
    }
}

alias! {
    internal NewAssistantMessage = NewAssistantMessageFields as And<Omit<AssistantMessage,
        NewAssistantMessagePart1Argument2Value>, NewAssistantMessagePart2Shape>;
}

record! {
    #[doc = "Input whose acceptance creates one tool-result message."]
    exported named data ToolResultMessageInput {
        readonly call_id: ToolCallId => "callId";
        readonly content: ReadonlyArray<ContentBlock> => "content";
        readonly is_error: bool => "isError";
    }
}

publish_schema! {
    emit {
        link(type_only [[MessageId], [ToolCallId]] from "../primitives/brand.ts");
        link(type_only [[ContentBlock], [ToolResultBlock]] from "./content.ts");
        section();
        item(AssistantProvenance);
        item(ModelMessageSource);
        item(ToolMessageSource);
        item(AgentMessageSource);
        item(A2AMessageSource);
        item(MessageSourceMap);
        item(MessageSource);
        item(Message);
        item(UserMessage);
        item(AssistantMessage);
        item(ToolResultMessage);
        item(NewMessage);
        item(NewUserMessage);
        item(NewAssistantMessage);
    }
}
publish_schema! {
    emit_tool_result_input {
        item(ToolResultMessageInput);
    }
}
