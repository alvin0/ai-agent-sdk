use super::{Js, JsResult, Type, agent::overlay, compaction_windows, iterable, session::freeze};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let name = js.get_static(args, "0")?;
    let history = js.get_static(args, "1")?;
    let surface = js.get_static(args, "2")?;
    let value = js.get_static(args, "3")?;
    let hook = js.get_static(args, "4")?;
    if js.equal(&name, &js.string("view")) {
        return view(js, &history, (surface, value), &hook);
    }
    let mut pruned = 0_u32;
    iterable::for_each(js, &surface, |node| {
        if prune(js, &history, &node, (&value, &hook))? {
            pruned += 1;
        }
        Ok(())
    })?;
    Ok(js.number(f64::from(pruned)))
}

fn view<J: Js>(js: J, history: &J::Value, (surface, pinned): (J::Value, J::Value), retain: &J::Value) -> JsResult<J> {
    let policy = js.call_static(history, "imageRetentionPolicy", &[])?;
    if js.is_undefined(&policy) {
        return js.record(&[("pinned", pinned), ("surface", surface)]);
    }
    let mut messages = Vec::new();
    iterable::for_each(js, &pinned, |message| {
        messages.push(message);
        Ok(())
    })?;
    iterable::for_each(js, &surface, |node| {
        messages.push(js.get_static(&node, "message")?);
        Ok(())
    })?;
    let projection = js.invoke(retain, &js.undefined(), &[js.array(&messages)?, policy])?;
    let messages = js.get_static(&projection, "messages")?;
    let count = js.get_static(&pinned, "length")?;
    let retained = js.call_static(&messages, "slice", &[js.number(0.0), count])?;
    let mut nodes = Vec::new();
    let mut index = 0_u32;
    iterable::for_each(js, &surface, |node| {
        let seq = js.get_static(&node, "seq")?;
        let offset = js.numeric(&js.get_static(&pinned, "length")?).unwrap_or_default() + f64::from(index);
        let message = js.get(&messages, &offset.to_string())?;
        nodes.push(freeze(js, js.record(&[("seq", seq), ("message", message)])?)?);
        index += 1;
        Ok(())
    })?;
    js.record(&[("pinned", retained), ("surface", freeze(js, js.array(&nodes)?)?)])
}

fn prune<J: Js>(
    js: J,
    history: &J::Value,
    node: &J::Value,
    (max, create): (&J::Value, &J::Value),
) -> JsResult<J, bool> {
    let message = js.get_static(node, "message")?;
    let source = js.get_static(&message, "source")?;
    if !js.equal(&js.get_static(&source, "kind")?, &js.string("tool")) {
        return Ok(false);
    }
    let blocks = text_blocks(js, &js.get_static(&message, "content")?)?;
    let plan = compaction_windows::prune(js, &js.array(&blocks)?, max)?;
    if js.nullish(&plan) {
        return Ok(false);
    }
    let rows = js.call_static(history, "entries", &[])?;
    let node_copy = node.clone();
    let mut scope = super::callback::CallbackScope::new(js);
    let same = scope.function(move |[entry, _, _]| {
        Ok(js.boolean(js.equal(&js.get_static(&entry, "seq")?, &js.get_static(&node_copy, "seq")?)))
    })?;
    let original = js.call_static(&rows, "find", &[same])?;
    let event = js.opt_get_static(&original, "event")?;
    if !js.equal(&js.opt_get_static(&event, "kind")?, &js.string("tool-result")) {
        return Ok(false);
    }
    let content = rewrite(js, &js.get_static(&message, "content")?, &js.get_static(&plan, "cut")?)?;
    let source = js.get_static(&js.get_static(node, "message")?, "source")?;
    let replacement = js.invoke(
        create,
        &js.undefined(),
        &[js.record(&[("role", js.string("user")), ("source", source), ("content", content)])?],
    )?;
    append(js, history, (node, &event), (&plan, replacement))?;
    Ok(true)
}

fn append<J: Js>(
    js: J,
    history: &J::Value,
    (node, event): (&J::Value, &J::Value),
    (plan, replacement): (&J::Value, J::Value),
) -> JsResult<J, ()> {
    let prune = js.record(&[
        ("kind", js.string("compaction-prune")),
        ("callId", js.get_static(event, "callId")?),
        ("originalSeq", js.get_static(node, "seq")?),
        ("charsBefore", js.get_static(plan, "before")?),
        ("charsAfter", js.get_static(plan, "after")?),
    ])?;
    let event = overlay(js, event.clone(), &[("message", replacement)])?;
    let surface = js.record(&[
        ("op", js.string("replace")),
        ("from", js.get_static(node, "seq")?),
        ("to", js.get_static(node, "seq")?),
        ("targets", js.array(&[js.get_static(node, "seq")?])?),
    ])?;
    let rows = js.array(&[
        js.record(&[("event", prune)])?,
        js.record(&[("event", event), ("surfaceOp", surface)])?,
    ])?;
    js.call_static(history, "appendBatch", &[rows])?;
    Ok(())
}

fn rewrite<J: Js>(js: J, content: &J::Value, cut: &J::Value) -> JsResult<J> {
    let mut result = Vec::new();
    iterable::for_each(js, content, |block| {
        if !tagged(js, &block, "tool-result")? {
            result.push(block);
            return Ok(());
        }
        let copy = overlay(js, block.clone(), &[])?;
        let mut children = Vec::new();
        iterable::for_each(js, &js.get_static(&block, "content")?, |child| {
            if tagged(js, &child, "text")? {
                let copy = overlay(js, child.clone(), &[])?;
                let text = js.invoke(cut, &js.undefined(), &[js.get_static(&child, "text")?])?;
                js.set(&copy, "text", &text)?;
                children.push(copy);
            } else {
                children.push(child);
            }
            Ok(())
        })?;
        js.set(&copy, "content", &js.array(&children)?)?;
        result.push(copy);
        Ok(())
    })?;
    js.array(&result)
}

fn tagged<J: Js>(js: J, value: &J::Value, tag: &str) -> JsResult<J, bool> {
    let kind = js.get_static(value, "type")?;
    Ok(js.type_of(&kind) == Type::String && js.equal(&kind, &js.string(tag)))
}

fn text_blocks<J: Js>(js: J, content: &J::Value) -> JsResult<J, Vec<J::Value>> {
    let mut blocks = Vec::new();
    iterable::for_each(js, content, |block| {
        if !tagged(js, &block, "tool-result")? {
            return Ok(());
        }
        let children = js.get_static(&block, "content")?;
        let append = |child| {
            if tagged(js, &child, "text")? {
                blocks.push(child);
            }
            Ok(())
        };
        iterable::for_each(js, &children, append)
    })?;
    Ok(blocks)
}
