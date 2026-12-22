use super::{Js, JsResult};
use crate::js_glue::{Type, callback::bind_callback};

pub(super) fn mode<J: Js>(js: J, hooks: &J::Value, [sender, target, request]: [J::Value; 3]) -> JsResult<J> {
    let same = js.equal(&js.get(&target, "kind")?, &js.string("local")) && js.equal(&sender, &target);
    let facts = js.record(&[("same", js.boolean(same)), ("kind", js.get(&target, "kind")?)])?;
    let data = js.record(&[("target", target), ("request", request)])?;
    let effect = bind_callback(js, &data, move |[data, kind, _]| {
        if js.equal(&kind, &js.string("name")) {
            return js.get(&js.get(&data, "target")?, "name");
        }
        let delivery = js.get(&js.get(&data, "request")?, "delivery")?;
        Ok(match js.type_of(&delivery) {
            Type::Null | Type::Undefined => js.null(),
            Type::String => delivery,
            _ => js.boolean(false),
        })
    })?;
    js.call(hooks, "agentPolicy", &[js.string("teamDelivery"), facts, effect])
}

pub(super) fn frame<J: Js>(js: J, hooks: &J::Value, [id, sender, request, limit]: [J::Value; 4]) -> JsResult<J> {
    let content = js.call(hooks, "messageContent", &[js.get(&request, "message")?, limit.clone()])?;
    let title = js.call(
        &js.string("A2A message "),
        "concat",
        &[id, js.string(" from "), js.get(&sender, "name")?, js.string(":")],
    )?;
    let block = js.record(&[("type", js.string("text")), ("text", title)])?;
    let mut blocks = vec![block];
    let content = js.call(&js.global_value("Array")?, "from", &[content])?;
    blocks.extend(js.elements(&content)?);
    let framed = js.call(hooks, "deepCloneFreeze", &[js.array(&blocks)?])?;
    let bytes = js.call(hooks, "byteLength", std::slice::from_ref(&framed))?;
    if js.numeric(&bytes).unwrap_or_default() > js.numeric(&limit).unwrap_or_default() {
        let message = js.call(
            &js.string("A2A message exceeds the "),
            "concat",
            &[limit, js.string("-byte limit")],
        )?;
        return Err(js.throw(js.new_instance("Error", &[message])?));
    }
    js.record(&[("framed", framed), ("contentBytes", bytes)])
}

pub(super) fn local_id<J: Js>(js: J, member: &J::Value) -> JsResult<J> {
    js.get(&js.get(&js.get(member, "session")?, "definition")?, "id")
}

pub(super) fn record<J: Js>(js: J, hooks: &J::Value, [identity, delivery, payload]: [J::Value; 3]) -> JsResult<J> {
    let id = js.get(&identity, "id")?;
    let team = js.get(&identity, "teamId")?;
    let sender = js.get(&identity, "sender")?;
    let target = js.get(&identity, "target")?;
    let framed = js.get(&payload, "framed")?;
    let result = js.get(&payload, "result")?;
    let sender_name = js.get(&sender, "name")?;
    let sender_id = local_id(js, &sender)?;
    let target_name = js.get(&target, "name")?;
    let target_id = if js.equal(&js.get(&target, "kind")?, &js.string("local")) {
        local_id(js, &target)?
    } else {
        js.get(&js.get(&target, "transport")?, "agentId")?
    };
    let record = js.record(&[
        ("id", id),
        ("teamId", team),
        ("sender", sender_name),
        ("senderAgentId", sender_id),
        ("target", target_name),
        ("targetAgentId", target_id),
        ("delivery", delivery),
        ("content", framed),
        ("status", js.string("accepted")),
        (
            "createdAt",
            js.call(&js.new_instance("Date", &[])?, "toISOString", &[])?,
        ),
    ])?;
    if !js.is_undefined(&result) {
        js.define(&record, "result", &result)?;
    }
    js.call(hooks, "deepCloneFreeze", &[record])
}
