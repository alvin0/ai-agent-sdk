use super::{Js, JsResult, call_value, promise};
use crate::js_glue::callback::bind_callback;
use crate::js_glue::promise::Scope;
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let action = js.get(args, "0")?;
    let name = js.call(&js.string("instructions."), "concat", &[action])?;
    let input = js.record(&[("sep", js.get(&hooks, "sep")?)])?;
    js.spread(&input, js.get(args, "1")?)?;
    let extra = js.get(args, "2")?;
    let runtime = js.get(&hooks, "runtime")?;
    if method == "instructionsTask" {
        let options = js.record(&[("callbacks", callbacks(js, &hooks)?)])?;
        return js.call(&runtime, "run", &[name, input, options, extra]);
    }
    let state = js.record(&[("hooks", hooks), ("effect", extra)])?;
    let effect = bind_callback(js, &state, move |[state, kind, payload]| {
        let hooks = js.get(&state, "hooks")?;
        if js.equal(&kind, &js.string("resolve")) {
            js.call(&hooks, "resolve", &js.elements(&payload)?)
        } else {
            let effect = js.get(&state, "effect")?;
            if js.nullish(&effect) {
                Ok(js.undefined())
            } else {
                js.invoke(&effect, &js.undefined(), &[kind, payload])
            }
        }
    })?;
    js.call(&runtime, "policy", &[name, input, effect])
}

fn callbacks<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let mut entries = Vec::new();
    for (name, action) in [
        ("node.path.join", "join"),
        ("node.path.resolve", "resolve"),
        ("node.fs.stat", "stat"),
        ("node.fs.read_text", "read"),
    ] {
        let callback = bind_callback(js, hooks, move |[hooks, input, signal]| match action {
            "join" | "resolve" => js.call(&hooks, action, &js.elements(&input)?),
            "stat" => stat(js, hooks, input),
            _ => read(js, hooks, input, signal),
        })?;
        entries.push(js.array(&[js.string(name), callback])?);
    }
    js.new_instance("Map", &[js.array(&entries)?])
}

fn stat<J: Js>(js: J, hooks: J::Value, path: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let stat = js.call(&hooks, "stat", &[path])?;
        let info = match scope.wait_result(Ok(stat)).await {
            Ok(info) => info,
            Err(error) => {
                js.caught(error)?;
                return Ok(js.undefined());
            }
        };
        js.record(&[
            ("file", js.call(&info, "isFile", &[])?),
            ("size", js.get(&info, "size")?),
            ("mtimeMs", js.get(&info, "mtimeMs")?),
        ])
    })
}

fn read<J: Js>(js: J, hooks: J::Value, input: J::Value, signal: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let result = async {
            let path = js.get(&input, "path")?;
            let limit = js.get(&input, "limit")?;
            let handle = call_value(js, &scope, "node.fs.open", || {
                js.call(&hooks, "open", &[path, js.string("r")])
            })
            .await?;
            let end = js.call(
                &js.global_value("Math")?,
                "min",
                &[limit, js.number(9_007_199_254_740_991.0)],
            )?;
            let options = js.record(&[("end", end), ("signal", signal)])?;
            let stream = js.call(&handle, "createReadStream", &[options])?;
            let key = js.get(&js.global_value("Symbol")?, "asyncIterator")?;
            let method = js.call(&js.global_value("Reflect")?, "get", &[stream.clone(), key])?;
            let iter = js.invoke(&method, &stream, &[])?;
            let next = js.get(&iter, "next")?;
            let chunks = collect(js, &scope, &iter, &next).await?;
            let buffer = js.call(&js.get(&hooks, "Buffer")?, "concat", from_ref(&chunks))?;
            js.call(&buffer, "toString", &[js.string("utf8")])
        }
        .await;
        result.or_else(|error| {
            js.caught(error)?;
            Ok(js.undefined())
        })
    })
}

async fn collect<J: Js>(js: J, scope: &Scope<J>, iter: &J::Value, next: &J::Value) -> JsResult<J> {
    let mut chunks = Vec::new();
    loop {
        let item = call_value(js, scope, "node.fs.read_text", || js.invoke(next, iter, &[])).await?;
        if js.truthy(&js.get(&item, "done")?) {
            return js.array(&chunks);
        }
        chunks.push(js.get(&item, "value")?);
    }
}
