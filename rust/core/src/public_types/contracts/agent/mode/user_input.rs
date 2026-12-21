//! Core contract schema for `agent/mode/user-input.ts`.

use crate::public_types::*;
schema_ref!(brand ToolCallId [ToolCallId] => "ToolCallId");

record! {
    exported named data UserInputOption {
        #[doc = "Short text shown on the choice button."]
        readonly label: String => "label";
        #[doc = "One sentence explaining the consequence or trade-off."]
        readonly description: String => "description";
    }
}

record! {
    exported named data UserInputQuestion {
        #[doc = "Stable snake_case key used to map the answer."]
        readonly id: String => "id";
        #[doc = "Compact UI heading (12 characters or fewer is recommended)."]
        readonly header: String => "header";
        #[doc = "The single question shown to the user."]
        readonly question: String => "question";
        #[doc = "Two or three mutually exclusive suggestions. Free-form input is separate."]
        readonly options: ReadonlyArray<UserInputOption> => "options";
        #[doc = "A UI should offer a free-form answer in addition to the suggestions."]
        readonly allow_free_form: Bool<true> => "allowFreeForm";
    }
}

record! {
    exported named data UserInputRequest {
        #[doc = "The provider tool-call id is the durable correlation id."]
        readonly request_id: ToolCallId => "requestId";
        readonly call_id: ToolCallId => "callId";
        readonly turn: f64 => "turn";
        readonly step: f64 => "step";
        readonly questions: ReadonlyArray<UserInputQuestion> => "questions";
        readonly is_blocking: Bool<true> => "isBlocking";
    }
}

record! {
    exported named data UserInputAnswer {
        #[doc = "One or more selected labels or free-form strings."]
        readonly answers: ReadonlyArray<String> => "answers";
    }
}

record! {
    exported named data UserInputResponse {
        #[doc = "Answers keyed by {@link UserInputQuestion.id}."]
        readonly answers: Readonly<Record<String, UserInputAnswer>> => "answers";
    }
}

literals! {
    internal inline UserInputDecisionAbortValue {
        Abort => "abort",
    }
}

union! {
    exported named data UserInputDecision {
        UserInputResponse(Box<UserInputResponse>),
        Abort(UserInputDecisionAbortValue),
    }
}

record! {
    exported named host UserInputBroker {
        readonly request: JsFn<(Arg<symbols::Request, UserInputRequest>, OptArg<symbols::Signal, AbortSignal>,
            ), Promise<UserInputDecision>> => "request";
    }
}

record! {
    exported named host InteractiveUserInputBroker extends [UserInputBroker] flatten [base: UserInputBroker] {
        method pending: JsFn<(), ReadonlyArray<UserInputRequest>> => "pending";
        method on_request: JsFn<(Arg<symbols::Listener, JsFn<(Arg<symbols::Request, UserInputRequest>,),
            Void>>,), JsFn<(), Void>> => "onRequest";
        method resolve: JsFn<(Arg<symbols::RequestId, ToolCallId>, Arg<symbols::Response, UserInputResponse>,
            ), bool> => "resolve";
        method abort_all: JsFn<(), Void> => "abortAll";
    }
}

record! {
    exported named data InteractiveUserInputBrokerOptions {
        #[doc = "Maximum requests parked across concurrent sessions. Defaults to 1,024."]
        readonly max_pending: f64 => "maxPending", "Option::is_none";
    }
}

publish_schema! {
    emit {
        comment("Human input as a resumable, call-id-addressed boundary.");
        link(type_only [[ToolCallId]] from "../../primitives/index.ts");
        section();
        item(UserInputOption);
        item(UserInputQuestion);
        item(UserInputRequest);
        item(UserInputAnswer);
        item(UserInputResponse);
        item(UserInputDecision);
        section();
        item(UserInputBroker);
        item(InteractiveUserInputBroker);
        item(InteractiveUserInputBrokerOptions);
    }
}
