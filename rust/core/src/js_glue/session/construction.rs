use super::policy;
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
