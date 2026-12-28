//! Keep publication, input release and accounting on the caller's stack.
use super::{Args, Js, JsResult, Run};
pub(in crate::js_glue::run_effects) fn channel<J: Js>(
    js: J,
    state: &J::Value,
    ports: &J::Value,
    options: &J::Value,
) -> JsResult<J> {
    let run = Run::new(js, state.clone());
    run.put("host", ports)?;
    run.put("options", options)?;
    let receive = if js.is_undefined(&run.get("ledger")?) {
        state.clone()
    } else {
        bind_pair!(run, receive_turn)?
    };
    run.host(
        "turnChannel",
        &[run.get("engine")?, bind_pair!(run, start_turn)?, receive],
    )
}
impl<J: Js> Run<J> {
    fn start_turn(&self, [input, ..]: Args<J>) -> JsResult<J> {
        self.accept_turn(|| self.start_packet(input))
    }
    fn receive_turn(&self, [apply, ..]: Args<J>) -> JsResult<J> {
        self.accept_turn(|| self.js.invoke(&apply, &self.js.undefined(), &[]))
    }
    fn start_packet(&self, input: J::Value) -> JsResult<J> {
        let j = self.js;
        let [engine, config, ledger, history, owner] =
            j.read_slots(&self.state, ["engine", "config", "ledger", "history", "owner"])?;
        let start = j.get_static(&engine, "startTurn")?;
        let stringify = self.live_method("JSON", "stringify")?;
        let command = self.copy(input, &[("retainMessages", j.boolean(true))])?;
        let data = j.record_static(&[
            ("config", config),
            ("command", command),
            ("terminalOnly", j.boolean(j.is_undefined(&ledger))),
            ("responseBytes", self.field("options", "maxModelResponseBytes")?),
        ])?;
        let packet = j.invoke(&start, &engine, &[stringify(data)?, history])?;
        self.put("started", &j.boolean(true))?;
        self.put("releaseInput", &self.host("openTurnInput", &[owner, engine])?)?;
        Ok(packet)
    }
    fn fail_turn(&self, ledger: &J::Value, error: J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let aborted = j.get_static(&self.field("scope", "signal")?, "aborted")?;
        j.call_static(ledger, "fail", &[error, aborted])?;
        Ok(())
    }
    fn accept_turn(&self, apply: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
        let j = self.js;
        let ledger = self.get("ledger")?;
        match apply().and_then(|packet| self.publish_turn(&ledger, packet)) {
            Ok(value) => Ok(value),
            Err(error) if !j.nullish(&ledger) => {
                let cause = j.caught(error)?;
                self.fail_turn(&ledger, cause.clone())?;
                Err(j.throw(cause))
            }
            Err(error) => Err(error),
        }
    }
    fn publish_turn(&self, ledger: &J::Value, raw: J::Value) -> JsResult<J> {
        let j = self.js;
        let packet = self.host("decodeRunPublication", &[raw])?;
        for key in ["turnExit", "failure", "admissionFailure"] {
            if !j.is_undefined(&j.get_static(&packet, key)?) {
                j.opt_call(&self.state, "releaseInput", &[])?;
                break;
            }
        }
        if !j.is_undefined(ledger) {
            j.call_static(ledger, "publish", std::slice::from_ref(&packet))?;
            let failure = j.get_static(&packet, "failure")?;
            if j.text(&j.opt_get_static(&failure, "kind")?).as_deref() == Some("host-failure") {
                let errors = self.field("effects", "errors")?;
                let key = j.get_static(&failure, "error")?;
                let cause = j.call_static(&j.global_value("Reflect")?, "get", &[errors, key])?;
                self.fail_turn(ledger, cause)?;
            }
        }
        Ok(packet)
    }
}
