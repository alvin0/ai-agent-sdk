use super::{Session, bound, policy};
use crate::js_glue::{Js, JsResult};
use serde_json::Value;

pub(super) fn resume<J: Js>(js: J, hooks: &J::Value, args: &J::Value) -> JsResult<J> {
    let [create, definition, options, restore] = js.read_slots(args, ["0", "1", "2", "3"])?;
    let snapshot = js.get_static(&options, "snapshot")?;
    let runtime = js.object()?;
    js.copy_except(&runtime, &options, &["snapshot"])?;
    let mut conversation = js.undefined();
    let mut history = js.undefined();
    let mut memory = js.undefined();
    let mut session = js.undefined();
    policy(js, "sessionResume", &Value::Null, |step, _| {
        match step {
            "validate" => {
                let validate = js.get_static(hooks, "validateSessionSnapshot")?;
                js.invoke(
                    &validate,
                    &js.undefined(),
                    &[
                        snapshot.clone(),
                        js.get_static(&definition, "id")?,
                        js.get_static(&js.get_static(&definition, "skillOptions")?, "maxSkills")?,
                    ],
                )?;
            }
            "conversation" => conversation = js.get_static(&snapshot, "conversationId")?,
            "history" => {
                history = js.call_static(
                    &js.get_static(hooks, "History")?,
                    "fromSnapshot",
                    &[
                        js.get_static(&snapshot, "history")?,
                        js.get_static(&runtime, "historyLimits")?,
                        js.get_static(&runtime, "imageRetention")?,
                    ],
                )?
            }
            "memory" => {
                memory = js.call_static(
                    &js.get_static(hooks, "AgentMemory")?,
                    "fromSnapshot",
                    &[
                        js.get_static(&snapshot, "memory")?,
                        js.get_static(&definition, "memory")?,
                    ],
                )?
            }
            "create" => {
                let input = js.object()?;
                js.spread(&input, runtime.clone())?;
                js.set_static(&input, "conversationId", &conversation)?;
                js.set_static(&input, "history", &history)?;
                js.set_static(&input, "memory", &memory)?;
                session = js.invoke(&create, &js.undefined(), &[input])?;
            }
            "activations" => {
                js.invoke(&restore, &js.undefined(), std::slice::from_ref(&session))?;
            }
            _ => return Err(js.error("Error", "Unknown session resume effect")),
        }
        Ok(Value::Null)
    })?;
    Ok(session)
}

// Empty sessions have no queued input or idle waiters. Defer their callback
// graphs until the first consumer, retaining one instance across resets.
impl<J: Js> Session<J> {
    pub(super) fn input_state(&self) -> JsResult<J> {
        let input = self.get("inputState")?;
        if !self.js.is_undefined(&input) {
            return Ok(input);
        }
        let options = self.js.record_static(&[
            ("history", self.bind("compactionHistory", &[])?),
            ("historyLimits", self.bind("historyLimits", &[])?),
            ("isRunning", self.bind("running", &[])?),
        ])?;
        let input = self.construct("SessionInputState", &[options])?;
        self.set("inputState", &input)?;
        Ok(input)
    }

    pub(super) fn idle_state(&self) -> JsResult<J> {
        let idle = self.get("idleState")?;
        if !self.js.is_undefined(&idle) {
            return Ok(idle);
        }
        let idle = self.construct("SessionIdleState", &[bound(self.js, &self.state, "running", &[])?])?;
        self.set("idleState", &idle)?;
        Ok(idle)
    }
}
