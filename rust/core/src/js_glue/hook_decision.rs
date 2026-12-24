//! The decision that a user hook returned.
//! It can be an instance of a class with inherited or computed fields, which
//! JSON loses. So read the fields that the engine knows from the value itself.
use super::{Js, JsResult, Type};

type Fields = &'static [&'static str];
/// The words with an effect and their fields, then the fields for any other word.
pub(super) type Words = (&'static [(&'static str, Fields)], Fields);

const DENY: (&str, Fields) = ("deny", &["reason", "by"]);
const PROJECTION: Fields = &["messages", "prepend"];

/// The reason of `ask` is read later, once for each reader.
pub(super) const TOOL: Words = (&[DENY, ("ask", &[])], &[]);
/// The review of replaced arguments can only refuse them.
pub(super) const REVIEW: Words = (&[DENY], &[]);
pub(super) const TERMINAL: Words = (&[("yield", &[]), ("continue", &["messages"])], &[]);
/// The turn cannot continue any more, so nothing asks for the messages.
pub(super) const FINAL: Words = (&[("yield", &[])], &[]);

/// Read a field as the expression `value.key` does.
pub(super) fn field<J: Js>(js: J, value: &J::Value, key: &'static str) -> JsResult<J> {
    let name = match js.type_of(value) {
        Type::Object | Type::Function => return js.get_static(value, key),
        Type::Undefined => "undefined",
        Type::Null => "null",
        _ => return Ok(js.undefined()),
    };
    let message = format!("Cannot read properties of {name} (reading '{key}')");
    Err(js.error("TypeError", &message))
}

/// Ask for one word.
pub(super) fn says<J: Js>(js: J, value: &J::Value, word: &str) -> JsResult<J, bool> {
    Ok(js.text(&field(js, value, "kind")?).as_deref() == Some(word))
}

fn copy<J: Js>(js: J, facts: &J::Value, value: &J::Value, fields: Fields) -> JsResult<J, ()> {
    for key in fields {
        let value = field(js, value, key)?;
        if !js.is_undefined(&value) {
            js.set_static(facts, key, &value)?;
        }
    }
    Ok(())
}

/// Ask for each word in turn. A getter can answer each question in another
/// way, and a call that one of the answers refuses must not start.
pub(super) fn read<J: Js>(js: J, value: &J::Value, words: Words) -> JsResult<J> {
    Ok(decide(js, value, words)?.0)
}

/// Read the decision and tell which of the words it says.
pub(super) fn decide<J: Js>(
    js: J,
    value: &J::Value,
    (words, other): Words,
) -> JsResult<J, (J::Value, Option<&'static str>)> {
    let facts = js.object()?;
    for (word, fields) in words {
        if says(js, value, word)? {
            js.set_static(&facts, "kind", &js.string(word))?;
            copy(js, &facts, value, fields)?;
            return Ok((facts, Some(word)));
        }
    }
    copy(js, &facts, value, other)?;
    Ok((facts, None))
}

/// The session looks at the answer of `beforeStep` before it adds memory to the
/// request, and the turn looks again before it sends the request. The last
/// answer decides.
pub(super) fn step<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    let projection = js.object()?;
    let early = says(js, value, "reject")?;
    if !early {
        copy(js, &projection, value, PROJECTION)?;
    }
    if says(js, value, "reject")? {
        let facts = js.record_static(&[("kind", js.string("reject"))])?;
        copy(js, &facts, value, &["reason"])?;
        return Ok(facts);
    }
    if early {
        copy(js, &projection, value, PROJECTION)?;
    }
    Ok(projection)
}
