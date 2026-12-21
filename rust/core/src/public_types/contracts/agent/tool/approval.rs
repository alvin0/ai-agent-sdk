//! Core contract schema for `agent/tool/approval.ts`.

use crate::public_types::*;
schema_ref!(brand ToolCallId [ToolCallId] => "ToolCallId");

literals! {
    #[doc = "What the approver decided."]
    exported named ApprovalDecision {
        Allow => "allow",
        Deny => "deny",
        Abort => "abort",
    }
}

record! {
    #[doc = "One request for permission."]
    exported named data ApprovalRequest {
        #[doc = "SDK-generated, single-use identity. Never resolve using the provider call id."]
        readonly approval_request_id: String => "approvalRequestId";
        readonly provider_call_id: ToolCallId => "providerCallId";
        readonly run_id: String => "runId", "Option::is_none";
        readonly conversation_id: String => "conversationId", "Option::is_none";
        #[doc = "Provider-issued id of the call awaiting a decision."]
        readonly call_id: ToolCallId => "callId";
        readonly tool_name: String => "toolName";
        #[doc = "Parsed arguments, so an approver can show what is about to happen."]
        readonly args: Unknown => "args";
        #[doc = "Why permission is being asked, when an interceptor said."]
        readonly reason: String => "reason", "Option::is_none";
        readonly turn: f64 => "turn";
        readonly step: f64 => "step";
    }
}

record! {
    #[doc = "Decides whether a call may proceed."]
    exported named host ApprovalBroker {
        #[doc = "Ask for permission."]
        #[doc = "@param request - what is about to run."]
        #[doc = "@param signal - cancellation; an abort must settle the promise, not leak it."]
        #[doc = "@returns the decision."]
        readonly request: JsFn<(Arg<symbols::Request, ApprovalRequest>, OptArg<symbols::Signal, AbortSignal>,
            ), Promise<ApprovalDecision>> => "request";
    }
}

record! {
    #[doc = "A broker that publishes requests and waits to be answered by approval request id."]
    #[doc = ""]
    #[doc = "This is the interactive one. Wire {@link InteractiveApprovalBroker.onRequest} to"]
    #[doc = "a UI, and call {@link InteractiveApprovalBroker.resolve} when the human answers."]
    exported named host InteractiveApprovalBroker extends [ApprovalBroker] flatten [base: ApprovalBroker] {
        #[doc = "Requests still awaiting an answer, in the order they were asked."]
        method pending: JsFn<(), ReadonlyArray<ApprovalRequest>> => "pending";
        #[doc = "Observe requests."]
        #[doc = ""]
        #[doc = "Listeners are invoked AFTER the waiter is registered, so resolving"]
        #[doc = "synchronously from inside a listener is safe."]
        #[doc = "@param listener - receives each request."]
        #[doc = "@returns a disposer."]
        method on_request: JsFn<(Arg<symbols::Listener, JsFn<(Arg<symbols::Request, ApprovalRequest>,),
            Void>>,), JsFn<(), Void>> => "onRequest";
        #[doc = "Answer a pending request."]
        #[doc = "@param approvalRequestId - the SDK-issued request identity to answer."]
        #[doc = "@param decision - the answer."]
        #[doc = "@returns true when a pending request was answered; false when the id is"]
        #[doc = "  unknown, which happens legitimately if the turn was already cancelled."]
        method resolve: JsFn<(Arg<symbols::ApprovalRequestId, String>, Arg<symbols::Decision,
            ApprovalDecision>,), bool> => "resolve";
        #[doc = "Abort only pending requests belonging to this run."]
        method abort_run: JsFn<(Arg<symbols::RunId, String>,), Void> => "abortRun";
        #[doc = "Abort only pending requests belonging to this conversation."]
        method abort_session: JsFn<(Arg<symbols::ConversationId, String>,), Void> => "abortSession";
        #[doc = "Answer every outstanding request with `abort`."]
        #[doc = ""]
        #[doc = "Call this when a turn is torn down: a parked promise with no answer coming"]
        #[doc = "would keep the run alive forever."]
        method abort_all: JsFn<(), Void> => "abortAll";
    }
}

record! {
    exported named data InteractiveApprovalBrokerOptions {
        #[doc = "Maximum requests parked across concurrent sessions. Defaults to 1,024."]
        readonly max_pending: f64 => "maxPending", "Option::is_none";
    }
}

record! {
    #[doc = "Optional durable approval journal, separate from conversation snapshots."]
    #[doc = "The host owns loading pending records and reissuing a fresh approval on recovery;"]
    #[doc = "saved decisions are never automatically applied to a new request."]
    exported named host ApprovalStateStore {
        method save_pending: JsFn<(Arg<symbols::Request, ApprovalRequest>, OptArg<symbols::Signal,
            AbortSignal>,), Promise<Void>> => "savePending";
        method save_decision: JsFn<(Arg<symbols::Request, ApprovalRequest>, Arg<symbols::Decision,
            ApprovalDecision>, OptArg<symbols::Signal, AbortSignal>,), Promise<Void>> => "saveDecision";
    }
}

publish_schema! {
    emit {
        link(type_only [[ToolCallId]] from "../../primitives/index.ts");
        section();
        item(ApprovalDecision);
        item(ApprovalRequest);
        item(ApprovalBroker);
        section();
        item(InteractiveApprovalBroker);
        item(InteractiveApprovalBrokerOptions);
        section();
        item(ApprovalStateStore);
    }
}
