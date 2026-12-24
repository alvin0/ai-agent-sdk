//! The methods that a run gives to its host. All runs share one carrier for
//! each method. Only the host closure retains the run, so an abandoned cycle
//! stays collectable, and one call gives a run all its methods.
use super::{Js, JsResult, Method, Run};

macro_rules! carrier {
    ($js:ident, $method:ident) => {
        $js.entry(concat!("run.", stringify!($method)), |js, [state, a, b]| {
            Run::new(js, state).$method([a, b, js.undefined(), js.undefined()])
        })?
    };
}

impl<J: Js> Run<J> {
    pub(super) fn bind_methods(&self) -> JsResult<J, ()> {
        let j = self.js;
        let build = || self.host("methodBinder", &[short(j)?, long(j)?]);
        let bind = j.shared(("run.methods", short::<J> as *const () as usize), build)?;
        j.invoke(&bind, &j.undefined(), std::slice::from_ref(&self.state))?;
        Ok(())
    }
}

/// Methods with up to two arguments.
fn short<J: Js>(j: J) -> JsResult<J> {
    j.record_static(&[
        (
            "pull",
            j.entry("run.pull", |js, [state, id, ms]| Run::new(js, state).pull(id, ms))?,
        ),
        (
            "invocationContextForProvider",
            j.entry("run.context", |js, [state, ..]| Run::new(js, state).provider_context())?,
        ),
        ("beginObservationScope", carrier!(j, begin)),
        ("takeObservationReceipt", carrier!(j, end)),
        ("interrupted", carrier!(j, interrupt)),
        ("close", carrier!(j, close_model)),
        ("bindRunLogger", carrier!(j, bind_run_logger)),
        ("loggerContext", carrier!(j, logger_context)),
        (
            "teardown",
            j.entry("run.teardown", |js, [state, ..]| Run::new(js, state).teardown())?,
        ),
        ("entered", carrier!(j, entered)),
        ("failed", carrier!(j, failed)),
        ("remember", carrier!(j, checkpoint)),
        ("perform", carrier!(j, perform)),
        ("performWave", carrier!(j, issue_wave)),
        ("publishDetached", carrier!(j, detached)),
        ("estimateUsage", carrier!(j, estimate)),
        ("takeBackground", carrier!(j, background)),
        ("projectProgramTools", carrier!(j, project)),
        ("retireToolTimers", carrier!(j, retire)),
        ("markModelDispatchAbort", carrier!(j, mark_abort)),
        ("interruptedModel", carrier!(j, interrupt_model)),
        ("closeRun", carrier!(j, close_ports)),
        ("drainTools", carrier!(j, drain_tools)),
        ("disposeTools", carrier!(j, dispose_tools)),
        ("closeReason", carrier!(j, close_reason)),
        (
            "closeAround",
            j.entry("run.around", |js, [state, ..]| Run::new(js, state).close_around())?,
        ),
    ])
}

/// Methods with up to four arguments.
fn long<J: Js>(j: J) -> JsResult<J> {
    let carrier = |method: Method<J>| {
        let build = || j.function5(move |[state, a, b, c, d]| method(&Run::new(j, state), [a, b, c, d]));
        j.shared(("run.method", method as usize), build)
    };
    j.record_static(&[
        ("dispatch", carrier(Run::dispatch)?),
        ("closeForFailure", carrier(Run::close_failure)?),
        ("resultWave", carrier(Run::result_wave)?),
        ("resume", carrier(Run::resume_effects)?),
    ])
}
