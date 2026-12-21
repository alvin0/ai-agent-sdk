use super::{
    Js, JsResult, Type,
    callback::bind_callback,
    promise::{Scope, promise},
};
use std::slice::from_ref;

pub(super) fn run<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let operation = js.get(&args, "0")?;
    let input = js.get(&args, "1")?;
    let options = js.get(&args, "2")?;
    let signal = js.get(&args, "3")?;
    promise(js, |scope| async move {
        let state = js.record(&[
            ("hooks", hooks.clone()),
            ("options", options),
            ("files", js.new_instance("Map", &[])?),
            ("next", js.number(0.0)),
        ])?;
        let callbacks = callbacks(js, &state)?;
        let plan = js.record(&[("callbacks", callbacks)])?;
        let name = js.call(&js.string("skillFs."), "concat", &[operation])?;
        let runtime = js.get(&hooks, "runtime")?;
        let task = if js.is_undefined(&runtime) {
            js.call(&hooks, "task", &[name, input, plan, signal])
        } else {
            js.call(&runtime, "run", &[name, input, plan, signal])
        };
        let result = scope.wait_result(task).await;
        Fs { js, state }.release(&scope).await?;
        result
    })
}

fn callbacks<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let mut entries = Vec::new();
    for (effect, platform) in [
        ("node.path.join", Some(("join", true))),
        ("node.path.resolve", Some(("resolve", true))),
        ("node.skill.dirname", Some(("dirname", false))),
        ("node.skill.basename", Some(("basename", false))),
        ("node.skill.home", Some(("homedir", false))),
        ("node.skill.realpath", Some(("realpath", false))),
        ("node.skill.validate_candidate", None),
        ("node.skill.access", None),
        ("node.skill.inside", None),
        ("node.skill.stat", None),
        ("node.skill.open", None),
        ("node.skill.chunk", None),
        ("node.skill.close", None),
        ("node.skill.entries", None),
        ("node.skill.order", None),
        ("node.skill.yaml", None),
        ("node.skill.io", None),
    ] {
        let callback = bind_callback(js, state, move |[state, input, signal]| {
            let fs = Fs { js, state };
            match platform {
                Some((method, spread)) => fs.apply(method, input, spread),
                None => fs.dispatch(effect, input, signal),
            }
        })?;
        entries.push(js.array(&[js.string(effect), callback])?);
    }
    js.new_instance("Map", &[js.array(&entries)?])
}

struct Fs<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Fs<J> {
    fn effect(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&js.get(&self.state, "hooks")?, method)?, &js.undefined(), args)
    }

    fn dispatch(self, effect: &str, input: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        match effect {
            "node.skill.inside" => self.inside(&input),
            "node.skill.order" => order(js, &input),
            "node.skill.yaml" => self.yaml(&input),
            "node.skill.io" => self.observe(input),
            "node.skill.validate_candidate" => {
                let provider = js.get(&input, "provider")?;
                self.effect("validateCandidate", &[input, provider])
            }
            "node.skill.access" => promise(js, |scope| async move { self.access(&scope, input).await }),
            "node.skill.stat" => promise(js, |scope| async move { self.stat(&scope, input).await }),
            "node.skill.open" => promise(js, |scope| async move { self.open(&scope, input, signal).await }),
            "node.skill.chunk" => promise(js, |scope| async move { self.chunk(&scope, &input).await }),
            "node.skill.close" => promise(js, |scope| async move {
                scope.wait_result(self.close(input)).await?;
                Ok(js.undefined())
            }),
            "node.skill.entries" => promise(js, |scope| async move { self.entries(&scope, &input, &signal).await }),
            _ => Err(js.error("TypeError", "Unknown filesystem skill effect")),
        }
    }

    fn apply(&self, method: &str, input: J::Value, spread: bool) -> JsResult<J> {
        let args = if spread { self.js.elements(&input)? } else { vec![input] };
        self.effect(method, &args)
    }

    async fn access(&self, scope: &Scope<J>, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let pending = self.effect("access", &[input])?;
        match scope.wait_result(Ok(pending)).await {
            Ok(_) => Ok(js.boolean(true)),
            Err(error) => {
                js.caught(error)?;
                Ok(js.boolean(false))
            }
        }
    }

    fn inside(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let rel = self.effect("relative", &[js.get(input, "0")?, js.get(input, "1")?])?;
        let parent = js.call(&rel, "startsWith", &[js.string("..")])?;
        Ok(js.boolean(!js.truthy(&parent) && !js.truthy(&self.effect("isAbsolute", &[rel])?)))
    }

    async fn stat(&self, scope: &Scope<J>, path: J::Value) -> JsResult<J> {
        let js = self.js;
        let info = scope.wait_result(self.effect("stat", &[path])).await?;
        js.record(&[
            ("file", js.call(&info, "isFile", &[])?),
            ("directory", js.call(&info, "isDirectory", &[])?),
            ("size", js.get(&info, "size")?),
            ("mtimeMs", js.get(&info, "mtimeMs")?),
        ])
    }

    async fn open(&self, scope: &Scope<J>, path: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let file = scope.wait_result(self.effect("open", &[path, js.string("r")])).await?;
        if js.truthy(&js.get(&signal, "aborted")?) {
            scope.wait_result(js.call(&file, "close", &[])).await?;
            js.call(&signal, "throwIfAborted", &[])?;
        }
        let id = js.get(&self.state, "next")?;
        js.set(
            &self.state,
            "next",
            &js.number(js.numeric(&id).unwrap_or_default() + 1.0),
        )?;
        js.call(&js.get(&self.state, "files")?, "set", &[id.clone(), file])?;
        Ok(id)
    }

    async fn chunk(&self, scope: &Scope<J>, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let length = js.get(input, "size")?;
        let buf = js.call(
            &js.get(&js.get(&self.state, "hooks")?, "Buffer")?,
            "allocUnsafe",
            from_ref(&length),
        )?;
        let file = js.call(&js.get(&self.state, "files")?, "get", &[js.get(input, "handle")?])?;
        let read = js.call(
            &file,
            "read",
            &[buf.clone(), js.number(0.0), length, js.get(input, "offset")?],
        );
        let result = scope.wait_result(read).await?;
        js.call(
            &buf,
            "toString",
            &[js.string("base64"), js.number(0.0), js.get(&result, "bytesRead")?],
        )
    }

    fn close(&self, id: J::Value) -> JsResult<J> {
        let js = self.js;
        let files = js.get(&self.state, "files")?;
        let handle = js.call(&files, "get", from_ref(&id))?;
        js.call(&files, "delete", &[id])?;
        js.opt_call(&handle, "close", &[])
    }

    async fn release(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.js;
        let keys = js.call(&js.get(&self.state, "files")?, "keys", &[])?;
        let keys = js.call(&js.global_value("Array")?, "from", &[keys])?;
        let promise = js.global_value("Promise")?;
        let mut closing = Vec::new();
        for key in js.elements(&keys)? {
            closing.push(match self.close(key) {
                Ok(value) => value,
                Err(error) => js.call(&promise, "reject", &[js.caught(error)?])?,
            });
        }
        scope
            .wait_result(js.call(&promise, "allSettled", &[js.array(&closing)?]))
            .await?;
        Ok(())
    }

    async fn entries(&self, scope: &Scope<J>, input: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let directory = scope
            .wait_result(self.effect("opendir", &[js.get(input, "path")?]))
            .await?;
        let symbol = js.get(&js.global_value("Symbol")?, "asyncIterator")?;
        let method = js.call(&js.global_value("Reflect")?, "get", &[directory.clone(), symbol])?;
        let iterator = js.invoke(&method, &directory, &[])?;
        let items = js.array(&[])?;
        let limit = js.numeric(&js.get(input, "limit")?).unwrap_or(f64::NAN);
        let next = js.get(&iterator, "next")?;
        loop {
            let item = scope.wait_result(js.invoke(&next, &iterator, &[])).await?;
            if js.truthy(&js.get(&item, "done")?) {
                return Ok(items);
            }
            let entry = js.get(&item, "value")?;
            let length = self.append_entry(&items, signal, &entry);
            if length.as_ref().is_ok_and(|count| *count < limit) {
                continue;
            }
            let close = scope.wait_result(js.opt_call(&iterator, "return", &[])).await;
            return match (length, close) {
                (Err(error), Err(secondary)) => {
                    js.caught(secondary)?;
                    Err(error)
                }
                (Err(error), Ok(_)) | (Ok(_), Err(error)) => Err(error),
                (Ok(_), Ok(_)) => Ok(items),
            };
        }
    }

    fn append_entry(&self, items: &J::Value, signal: &J::Value, entry: &J::Value) -> JsResult<J, f64> {
        let js = self.js;
        js.call(signal, "throwIfAborted", &[])?;
        let row = js.record(&[
            ("name", js.get(entry, "name")?),
            ("file", js.call(entry, "isFile", &[])?),
            ("directory", js.call(entry, "isDirectory", &[])?),
        ])?;
        let length = js.call(items, "push", &[row])?;
        Ok(js.numeric(&length).unwrap_or_default())
    }

    fn yaml(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let path = to_string(js, js.get(input, "path")?)?;
        let options = js.record(&[("strict", js.boolean(true)), ("uniqueKeys", js.boolean(true))])?;
        let doc = self.effect("parseDocument", &[js.get(input, "text")?, options])?;
        let errors = js.get(&doc, "errors")?;
        if js.truthy(&js.get(&errors, "length")?) {
            let error = js.opt_get(&js.get(&js.get(&doc, "errors")?, "0")?, "message")?;
            let message = if js.nullish(&error) {
                "parse failed".to_owned()
            } else {
                to_string(js, error)?
            };
            return Err(js.error(
                "TypeError",
                &format!("skill metadata '{path}' is invalid YAML: {message}"),
            ));
        }
        let options = js.record(&[("maxAliasCount", js.number(0.0))])?;
        match js.call(&doc, "toJS", &[options]) {
            Ok(value) => Ok(value),
            Err(error) => {
                let cause = js.record(&[("cause", js.caught(error)?)])?;
                let message = js.string(&format!("skill metadata '{path}' contains unsupported YAML aliases"));
                Err(js.throw(js.new_instance("TypeError", &[message, cause])?))
            }
        }
    }

    fn observe(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = js.get(&self.state, "options")?;
        let outcome = (|| {
            let callback = js.get(&options, "onIo")?;
            if js.type_of(&callback) != Type::Undefined && !js.nullish(&callback) {
                let event = js.call(&js.global_value("Object")?, "freeze", &[event])?;
                js.invoke(&callback, &options, &[event])?;
            }
            Ok(())
        })();
        if let Err(error) = outcome {
            js.caught(error)?;
        }
        Ok(js.undefined())
    }
}

fn order<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let labels = js.get(input, "labels")?;
    let reverse = js.truthy(&js.get(input, "reverse")?);
    let (indexes, _owner) = js.scoped_function(move |[_, index, _]| Ok(index))?;
    let order = js.call(&labels, "map", &[indexes])?;
    let (compare, _owner) = js.scoped_function(move |[left, right, _]| {
        let a = js.get(&labels, &to_string(js, left)?)?;
        let b = js.get(&labels, &to_string(js, right)?)?;
        let ordering = js.call(&a, "localeCompare", &[b])?;
        Ok(if reverse {
            js.number(-js.numeric(&ordering).unwrap_or(f64::NAN))
        } else {
            ordering
        })
    })?;
    js.call(&order, "sort", &[compare])
}

fn to_string<J: Js>(js: J, value: J::Value) -> JsResult<J, String> {
    Ok(js.text(&js.global_call("String", &[value])?).unwrap_or_default())
}
