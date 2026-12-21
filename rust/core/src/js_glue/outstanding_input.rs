//! Whether a session still holds input its next run would answer, read from
//! the newest message back.

use super::{Js, JsResult};
use crate::session::{OutstandingInputFact, has_outstanding_session_input};

pub(super) fn outstanding<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let messages = js.get_static(args, "0")?;
    let hooks = js.get_static(args, "1")?;
    let count = length(js, &js.get_static(&messages, "length")?);
    let outstanding = has_outstanding_session_input(count, |index, fact| read(js, (&messages, &hooks), index, fact))?;
    Ok(js.boolean(outstanding))
}

fn length<J: Js>(js: J, value: &J::Value) -> u32 {
    let Some(length) = js
        .numeric(value)
        .filter(|&length| length > 0.0 && length <= f64::from(u32::MAX))
    else {
        return 0;
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "JavaScript array length is a u32"
    )]
    let length = length as u32;
    length
}

fn read<J: Js>(
    js: J,
    (messages, hooks): (&J::Value, &J::Value),
    index: u32,
    fact: OutstandingInputFact,
) -> JsResult<J, bool> {
    let message = js.get(messages, &index.to_string())?;
    let source = || js.get_static(&message, "source");
    Ok(match fact {
        OutstandingInputFact::App => js.text(&js.get_static(&source()?, "kind")?).as_deref() == Some("app"),
        OutstandingInputFact::Interrupted => {
            js.text(&js.get_static(&source()?, "producer")?).as_deref() == Some("turn-interrupted")
        }
        OutstandingInputFact::User => js.text(&js.get_static(&message, "role")?).as_deref() == Some("user"),
        OutstandingInputFact::ManagedNotice => {
            js.truthy(&js.call(hooks, "isManagedTeamNotice", std::slice::from_ref(&message))?)
        }
    })
}
