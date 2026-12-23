//! Walk own descriptors in JS trap order. A repeated sibling is inspected
//! independently, while an edge to a current ancestor rejects the graph.
use super::{Js, JsResult, Type};
use crate::js_json::graph::flags as flag;

fn scalar<J: Js>(js: J, value: &J::Value, hooks: &J::Value) -> JsResult<J, u32> {
    Ok(match js.type_of(value) {
        Type::Number if !js.numeric(value).is_some_and(f64::is_finite) => flag::NON_FINITE,
        Type::Undefined => flag::UNDEFINED,
        Type::Function => flag::FUNCTION,
        Type::Other => {
            if js.truthy(&js.call_static(hooks, "symbol", std::slice::from_ref(value))?) {
                flag::SYMBOL
            } else {
                flag::BIGINT
            }
        }
        _ => 0,
    })
}

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = js.get_static(args, "0")?;
    let hooks = js.get_static(args, "1")?;
    let mode = js.text(&js.get_static(args, "2")?).unwrap_or_default();
    let mut prototype = js.get_static(args, "3")?;
    if mode == "clone" {
        if js.is_undefined(&prototype) || !js.equal(&prototype, &js.global_value("structuredClone")?) {
            return Ok(js.boolean(false));
        }
        match foreign(js, &prototype) {
            Ok(Some(value)) => prototype = value,
            Ok(None) => return Ok(js.boolean(false)),
            Err(error) => {
                js.caught(error)?;
                return Ok(js.boolean(false));
            }
        }
    }
    let facts = facts(js, input, &hooks, &prototype)?;
    Ok(if mode == "facts" {
        js.number(f64::from(facts))
    } else {
        js.boolean(crate::json_graph(0, facts, 0) == 1)
    })
}

// Tool calls already have live handles. Use the same trap order and error
// mapping without constructing a second dispatch packet in JavaScript.
pub(super) fn facts<J: Js>(js: J, input: J::Value, hooks: &J::Value, prototype: &J::Value) -> JsResult<J, u32> {
    Ok(match walk(js, input, hooks, prototype) {
        Ok(flags) => flags,
        Err(error) => {
            js.caught(error)?;
            flag::MISSING
        }
    })
}

fn foreign<J: Js>(js: J, clone: &J::Value) -> JsResult<J, Option<J::Value>> {
    let object = js.global_value("Object")?;
    let get = js.get_static(&object, "getPrototypeOf")?;
    let copy = js.invoke(clone, &js.undefined(), &[js.object()?])?;
    let proto = js.invoke(&get, &object, &[copy])?;
    Ok((js.type_of(&proto) == Type::Object
        && !js.equal(&proto, &js.get_static(&object, "prototype")?)
        && js.type_of(&js.call_static(&object, "getPrototypeOf", std::slice::from_ref(&proto))?) == Type::Null)
        .then_some(proto))
}

// The current ancestors. A flat graph has no edge to compare, so build the
// identity set only when the first nested object appears.
struct Path<J: Js> {
    js: J,
    nodes: Vec<J::Value>,
    set: Option<J::Value>,
}
impl<J: Js> Path<J> {
    fn new(js: J) -> Self {
        let nodes = Vec::new();
        Self { js, nodes, set: None }
    }
    fn enter(&mut self, node: &J::Value) -> JsResult<J, ()> {
        self.nodes.push(node.clone());
        self.update("add", Some(node.clone()))
    }
    fn leave(&mut self) -> JsResult<J, ()> {
        let node = self.nodes.pop();
        self.update("delete", node)
    }
    fn update(&self, op: &'static str, node: Option<J::Value>) -> JsResult<J, ()> {
        if let (Some(set), Some(node)) = (&self.set, node) {
            self.js.call_static(set, op, &[node])?;
        }
        Ok(())
    }
    fn has(&mut self, node: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let set = if let Some(set) = &self.set {
            set
        } else {
            let set = js.new_instance("Set", &[])?;
            for node in &self.nodes {
                js.call_static(&set, "add", std::slice::from_ref(node))?;
            }
            self.set.insert(set)
        };
        Ok(js.truthy(&js.call_static(set, "has", std::slice::from_ref(node))?))
    }
}

fn walk<J: Js>(js: J, input: J::Value, hooks: &J::Value, host: &J::Value) -> JsResult<J, u32> {
    if js.type_of(&input) != Type::Object {
        return scalar(js, &input, hooks);
    }
    let mut flags = 0;
    let mut pending = vec![(input, false)];
    let mut path = Path::new(js);
    let plain = js.get_static(hooks, "plain")?;
    let descriptor = js.get_static(hooks, "getOwnPropertyDescriptor")?;
    while let Some((item, exit)) = pending.pop() {
        if exit {
            path.leave()?;
            continue;
        }
        path.enter(&item)?;
        let array = js.is_array(&item)?;
        if !array && !plain_object(js, hooks, &item, (&plain, host))? {
            return Ok(flags | flag::EXOTIC);
        }
        let keys = js.call_static(hooks, "ownKeys", std::slice::from_ref(&item))?;
        let length = js.numeric(&js.get_static(&keys, "length")?).unwrap_or_default();
        let field = |key| js.invoke(&descriptor, &js.undefined(), &[item.clone(), key]);
        let length = if array {
            match count(js, &field(js.string("length"))?, length)? {
                Ok(count) => count,
                Err(flag) => return Ok(flags | flag),
            }
        } else {
            length
        };
        pending.push((item.clone(), true));
        let start = pending.len();
        let mut i = 0u32;
        while f64::from(i) < length {
            let key = field_key(js, array, i, &keys)?;
            if js.type_of(&key) != Type::String {
                return Ok(flags | flag::SYMBOL_KEY);
            }
            let child = match data(js, field(key)?, array)? {
                Ok(value) => value,
                Err(flag) => return Ok(flags | flag),
            };
            let object = js.type_of(&child) == Type::Object;
            if object && path.has(&child)? {
                return Ok(flags | flag::BACK_EDGE);
            }
            if object {
                pending.push((child, false));
            } else {
                flags |= scalar(js, &child, hooks)?
            }
            i += 1;
        }
        if let Some(children) = pending.get_mut(start..) {
            children.reverse()
        }
    }
    Ok(flags)
}

fn count<J: Js>(js: J, descriptor: &J::Value, length: f64) -> JsResult<J, Result<f64, u32>> {
    let value = js.opt_get_static(descriptor, "value")?;
    let Some(count) = js
        .numeric(&value)
        .filter(|n| n.fract() == 0. && (0.0..=9_007_199_254_740_991.).contains(n))
    else {
        return Ok(Err(flag::NON_INDEX_LENGTH));
    };
    Ok(if length == count + 1. {
        Ok(count)
    } else {
        Err(flag::EXTRA_KEYS)
    })
}

fn data<J: Js>(js: J, desc: J::Value, array: bool) -> JsResult<J, Result<J::Value, u32>> {
    if js.is_undefined(&desc) {
        return Ok(Err(flag::MISSING));
    }
    if !array && !js.truthy(&js.get_static(&desc, "enumerable")?) {
        return Ok(Err(flag::HIDDEN));
    }
    let value = js.get_static(&desc, "value")?;
    if js.is_undefined(&value) && !js.has(&desc, "value")? {
        return Ok(Err(flag::ACCESSOR));
    }
    Ok(Ok(value))
}

fn plain_object<J: Js>(
    js: J,
    hooks: &J::Value,
    item: &J::Value,
    (plain, host): (&J::Value, &J::Value),
) -> JsResult<J, bool> {
    let proto = js.call_static(hooks, "getPrototypeOf", std::slice::from_ref(item))?;
    Ok(js.type_of(&proto) == Type::Null || js.equal(&proto, plain) || js.equal(&proto, host))
}

fn field_key<J: Js>(js: J, array: bool, i: u32, keys: &J::Value) -> JsResult<J> {
    if array {
        Ok(js.string(&i.to_string()))
    } else {
        js.get(keys, &i.to_string())
    }
}
