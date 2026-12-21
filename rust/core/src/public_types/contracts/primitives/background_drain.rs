//! Core contract schema for `primitives/background-drain.ts`.

use crate::public_types::*;

alias! {
    internal Binding = GenericFn<symbols::T, Unconstrained, (Arg<symbols::Action, String>,
        OptArg<symbols::Value, Unknown>, OptArg<symbols::Callback, Unknown>,), Parameter<symbols::T>>;
}

record! {
    #[doc = "What a background step reports back."]
    exported named data DrainStepOutcome {
        #[doc = "Every exporter the step called delivered everything it was given."]
        readonly complete: bool => "complete";
        #[doc = "An exporter failed and is now paused on its own. The step may be incomplete"]
        #[doc = "without pausing the others: requests continue for the exporters still active."]
        readonly paced: bool => "paced", "Option::is_none";
        #[doc = "Something was delivered before the step was cut short (its deadline, or a"]
        #[doc = "yield). That is progress, not a failure: the drain continues without backing off."]
        readonly progressed: bool => "progressed", "Option::is_none";
    }
}

record! {
    exported named data BackgroundDrainRequest {
        #[doc = "Drain even when less than one batch is queued (e.g. a run just finished)."]
        readonly force: bool => "force", "Option::is_none";
    }
}

generic_record! {
    #[doc = "The queue owner's side of a {@link BackgroundDrain}."]
    exported named host BackgroundDrainHost<Targets (Targets2) [] []> {
        #[doc = "Exporters exist and the owner still admits and delivers events."]
        method can_drain: JsFn<(), bool> => "canDrain";
        #[doc = "Work worth one step for an exporter that is not paused: a full batch, or with"]
        #[doc = "`force` anything not yet in flight."]
        method has_backlog: JsFn<(Arg<symbols::Force, bool>,), bool> => "hasBacklog";
        #[doc = "The oldest queued work for one step (`batchesPerStep` batches); `undefined` when there is none."]
        method step_targets: JsFn<(), Either<Targets, Undefined>> => "stepTargets";
        #[doc = "Export `targets` on the owner's serial flush chain as a background attempt,"]
        #[doc = "stopping before the next batch once `yieldBeforeBatch` returns true."]
        method flush: JsFn<(Arg<symbols::Targets, Targets>, Arg<symbols::YieldBeforeBatch, JsFn<(), bool>>,),
            Promise<DrainStepOutcome>> => "flush";
        #[doc = "An explicit flush, checkpoint or shutdown is queued on the chain behind this step."]
        method foreground_waiting: JsFn<(), bool> => "foregroundWaiting";
        #[doc = "Append a task to the owner's serial flush chain."]
        method enqueue: JsFn<(Arg<symbols::Task, JsFn<(), Promise<Void>>>,), Void> => "enqueue";
        #[doc = "Monotonic time the earliest pause of an exporter with queued work ends, or"]
        #[doc = "`undefined`. The drain wakes itself then, so work held back by a pause is"]
        #[doc = "retried without waiting for the next capture."]
        method resume_at: JsFn<(), Either<f64, Undefined>> => "resumeAt", "Option::is_none";
    }
}

publish_schema! {
    emit {
        item(Binding);
        section();
        item(DrainStepOutcome);
        item(BackgroundDrainRequest);
        item(BackgroundDrainHost<Parameter<symbols::Targets2>>);
    }
}
