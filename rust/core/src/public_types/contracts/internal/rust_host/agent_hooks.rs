//! Core contract schema for `internal/rust-host/agent-hooks.ts`.

use crate::public_types::HookBaseInput;
use crate::public_types::HookEventName;
use crate::public_types::HookOutput;
use crate::public_types::contracts::agent::accounting::contracts::RunAccountingPort;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::message::value::UserMessage;
use crate::public_types::*;
schema_ref!(host HookMessageEvent => "HookMessageEvent");
schema_ref!(host LifecycleInbox => "LifecycleInbox");

literals! {
    internal inline IdentityArgument2Value {
        HookEventName => "hookEventName",
        Signal => "signal",
    }
}

alias! {
    exported Identity = Omit<Bare<HookBaseInput, symbols::HookBaseInput>, IdentityArgument2Value>;
}

union! {
    internal inline host ScopeOptionsEmitResultUnion {
        Void(Void),
        Promise(Promise<Void>),
    }
}

record! {
    exported named host ScopeOptions {
        mutable emit: JsFn<(Arg<symbols::Event, HookMessageEvent>,), ScopeOptionsEmitResultUnion> => "emit";
        mutable accounting: RunAccountingPort => "accounting", "Option::is_none";
        mutable logger: SdkLogger => "logger", "Option::is_none";
        mutable inbox: LifecycleInbox => "inbox", "Option::is_none";
    }
}

union! {
    internal inline data DriverStopReasonUnion {
        String(String),
        Undefined(Undefined),
    }
}

record! {
    internal named host Driver {
        readonly stop_reason: DriverStopReasonUnion => "stopReason";
        readonly worker_started: bool => "workerStarted";
        method set_position: JsFn<(Arg<symbols::At, Identity>,), Void> => "setPosition";
        method fire: GenericFn<symbols::E, HookEventName, (Arg<symbols::Event, Parameter<symbols::E>>,
            Arg<symbols::Payload, Obj>, OptArg<symbols::Signal, AbortSignal>, OptArg<symbols::At, Identity>,
            ), Promise<HookOutput<Parameter<symbols::E>>>> => "fire";
        method discard: JsFn<(), Void> => "discard";
        method notify: JsFn<(Arg<symbols::Event, HookEventName>, Arg<symbols::Message2, String>,),
            Promise<Void>> => "notify";
        method flush: JsFn<(), Promise<ReadonlyArray<UserMessage>>> => "flush";
    }
}

alias! {
    internal Binding = GenericFn<symbols::T, Unconstrained, (Arg<symbols::Name, String>,
        RestArg<symbols::Args, Vec<Unknown>>,), Parameter<symbols::T>>;
}

publish_schema! {
    emit {
        link(type_only [[RunAccountingPort]] from "../../agent/accounting/contracts.ts");
        section();
        link(type_only [[HookBaseInput], [HookEventName], [HookOutput], [HookRegistration], [HooksConfig]]
            from "../../agent/hooks/types.ts");
        link(type_only [[LifecycleHooksConfig], [HookMessageEvent], [LifecycleInbox]] from "./agent-hook-registry.ts");
        section();
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        section();
        binding([type UserMessage] "");
        section();
        item(Identity);
        item(ScopeOptions);
        item(Driver);
        item(Binding);
    }
}
