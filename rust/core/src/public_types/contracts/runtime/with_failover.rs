//! Core contract schema for `runtime/with-failover.ts`.

use crate::public_types::*;
schema_ref!(host ModelAdapter => "ModelAdapter");
schema_ref!(data ModelFailure [ModelFailure] => "ModelFailure");

record! {
    #[doc = "One way to serve the failover route."]
    exported named host FailoverMember {
        #[doc = "The adapter serving this member."]
        readonly adapter: ModelAdapter => "adapter";
        #[doc = "Route the adapter serves this member under."]
        readonly provider: String => "provider";
        #[doc = "Model id to request from this member; defaults to the requested id."]
        readonly model: String => "model", "Option::is_none";
        #[doc = "Name in failover events, and the key its replay state is kept under; defaults to `provider`. \
            Distinct."]
        readonly id: String => "id", "Option::is_none";
    }
}

record! {
    #[doc = "A call left one member for the next."]
    exported named data FailoverEvent {
        #[doc = "The failover route."]
        readonly provider: String => "provider";
        #[doc = "Member that failed."]
        readonly from: String => "from";
        #[doc = "Member tried next; `undefined` when none is left for this call."]
        readonly to: String as Either<String, Undefined> => "to", "Option::is_none", required;
        readonly failure: ModelFailure => "failure";
        #[doc = "How long later calls skip the failed member."]
        readonly cooldown_ms: f64 => "cooldownMs";
    }
}

record! {
    #[doc = "Options for {@link withFailover}."]
    exported named host WithFailoverOptions {
        #[doc = "Provider name reported for the route."]
        readonly display_name: String => "displayName", "Option::is_none";
        #[doc = "Whether a failure moves the call to the next member. Defaults to every"]
        #[doc = "failure except cancellation and a request no member could accept (invalid"]
        #[doc = "request, context window exceeded). When the first member tried fails this"]
        #[doc = "way the call ends; a later member failing this way is skipped without a"]
        #[doc = "cooldown (it may only differ from the first), and the earlier failure is reported."]
        readonly should_failover: JsFn<(Arg<symbols::Failure, ModelFailure>,), bool> => "shouldFailover",
            "Option::is_none";
        #[doc = "How long later calls skip a member after this failure; see {@link FAILOVER_POLICY}."]
        readonly cooldown_ms: JsFn<(Arg<symbols::Failure, ModelFailure>,), f64> => "cooldownMs", "Option::is_none";
        #[doc = "Observe each switch, for logging and alerting. Must not throw (a throw is ignored)."]
        readonly on_failover: JsFn<(Arg<symbols::Event, FailoverEvent>,), Void> => "onFailover", "Option::is_none";
        #[doc = "Monotonic clock in milliseconds; injectable for tests."]
        readonly now: JsFn<(), f64> => "now", "Option::is_none";
    }
}

publish_schema! {
    emit {
        binding([type ModelFailure] "");
        section();
        item(FailoverMember);
        item(FailoverEvent);
        item(WithFailoverOptions);
    }
}
