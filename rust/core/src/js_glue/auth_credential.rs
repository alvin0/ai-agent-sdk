use super::{
    Js, JsResult,
    callback::callback_with,
    promise::{Deferred, Scope, promise},
};

pub(super) fn factory<J: Js>(js: J, hooks: J::Value) -> JsResult<J> {
    let writers = js.new_instance("Map", &[])?;
    let state = js.record(&[("hooks", hooks), ("writers", writers)])?;
    callback_with(js, &state, |js, state, args| {
        let args = js.array(args)?;
        promise(js, |scope| async move { run(js, &scope, &state, &args).await })
    })
}

async fn run<J: Js>(js: J, scope: &Scope<J>, owner: &J::Value, args: &J::Value) -> JsResult<J> {
    let kind = js.get(args, "0")?;
    let location = js.get(args, "2")?;
    let hooks = js.get(owner, "hooks")?;
    let slot = match js.text(&kind).as_deref() {
        Some("read" | "revision") => None,
        _ => Some(writer_slot(js, js.get(owner, "writers")?, location.clone())?),
    };
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("lockedTask", js.get(args, "5")?),
        (
            "previous",
            slot.as_ref().map_or_else(|| js.undefined(), |slot| slot.0.clone()),
        ),
    ])?;
    let result = run_task(js, scope, state.clone(), args).await;
    let unlocked = unlock(js, scope, &state).await;
    if let Some((_, release)) = slot {
        js.invoke(&release, &js.undefined(), &[])?;
    }
    unlocked?;
    result
}

async fn run_task<J: Js>(js: J, scope: &Scope<J>, state: J::Value, args: &J::Value) -> JsResult<J> {
    let kind = js.get(args, "0")?;
    let provider = js.get(args, "1")?;
    let location = js.get(args, "2")?;
    let signal = js.get(args, "4")?;
    let hooks = js.get(&state, "hooks")?;
    let handlers = js.new_instance("Map", &[])?;
    for name in [
        "read",
        "wait_writer",
        "write_task",
        "prepare",
        "lock",
        "lock_symlink",
        "replace",
        "unlock",
    ] {
        let callback = callback_with(js, &state, move |js, state, args| {
            let input = args.first().cloned().unwrap_or_else(|| js.undefined());
            let signal = args.get(1).cloned().unwrap_or_else(|| js.undefined());
            effect(js, name, state, [input, signal])
        })?;
        js.call(&handlers, "set", &[js.string(&format!("node.auth.{name}")), callback])?;
    }
    let input = js.record(&[
        ("provider", provider),
        ("location", location),
        ("windows", js.get(&hooks, "windows")?),
    ])?;
    js.spread(&input, js.get(args, "3")?)?;
    let method = js.call(&js.string("auth."), "concat", &[kind])?;
    scope
        .wait_result(js.call(&hooks, "run", &[method, input, handlers, signal]))
        .await
}

fn writer_slot<J: Js>(js: J, writers: J::Value, location: J::Value) -> JsResult<J, (J::Value, J::Value)> {
    let mut previous = js.call(&writers, "get", std::slice::from_ref(&location))?;
    if js.is_undefined(&previous) {
        previous = js.call(&js.global_value("Promise")?, "resolve", &[])?;
    }
    let done = Deferred::new(js)?;
    let then = js.function(move |_| Ok(done.promise.clone()))?;
    let tail = js.call(&previous, "then", &[then])?;
    js.call(&writers, "set", &[location.clone(), tail.clone()])?;
    let data = js.array(&[previous.clone(), done.resolve, writers, location, tail])?;
    let release = callback_with(js, &data, |js, data, _| {
        let previous = js.get(&data, "0")?;
        let finish = callback_with(js, &data, |js, data, _| {
            js.invoke(&js.get(&data, "1")?, &js.undefined(), &[])?;
            let writers = js.get(&data, "2")?;
            let location = js.get(&data, "3")?;
            let current = js.call(&writers, "get", std::slice::from_ref(&location))?;
            if js.equal(&js.get(&data, "4")?, &current) {
                js.call(&writers, "delete", &[location])?;
            }
            Ok(js.undefined())
        })?;
        js.call(&previous, "then", &[finish])?;
        Ok(js.undefined())
    })?;
    Ok((previous, release))
}

fn effect<J: Js>(js: J, name: &str, state: J::Value, [input, signal]: [J::Value; 2]) -> JsResult<J> {
    let hooks = js.get(&state, "hooks")?;
    match name {
        "read" => js.call(
            &hooks,
            "readCredential",
            &[js.get(&input, "location")?, js.get(&input, "limit")?, signal],
        ),
        "wait_writer" => js.get(&state, "previous"),
        "write_task" => promise(js, |scope| async move {
            let task = js.get(&state, "lockedTask")?;
            if !js.nullish(&task) {
                scope.wait_result(js.invoke(&task, &js.undefined(), &[])).await?;
            } else {
                scope.checkpoint().await?;
            }
            Ok(js.undefined())
        }),
        "prepare" => {
            let directory = js.call(&hooks, "dirname", &[input])?;
            js.call(&hooks, "prepareDirectory", &[directory, signal])
        }
        "lock" => promise(js, |scope| async move {
            let dispose = scope
                .wait_result(js.call(&hooks, "acquireLock", std::slice::from_ref(&input)))
                .await?;
            if js.truthy(&js.get(&signal, "aborted")?) {
                scope.wait_result(js.invoke(&dispose, &js.undefined(), &[])).await?;
                js.call(&signal, "throwIfAborted", &[])?;
            }
            js.set(&state, "release", &dispose)?;
            Ok(input)
        }),
        "lock_symlink" => {
            let location = js.global_call("String", &[input])?;
            let lock = js.call(&location, "concat", &[js.string(".lock")])?;
            js.call(&hooks, "isSymlink", &[lock])
        }
        "replace" => {
            let replacing = js.call(
                &hooks,
                "replaceCredentialText",
                &[js.get(&input, "location")?, js.get(&input, "payload")?, signal],
            )?;
            js.set(&state, "replacing", &replacing)?;
            Ok(replacing)
        }
        _ => promise(js, |scope| async move { unlock(js, &scope, &state).await }),
    }
}

async fn unlock<J: Js>(js: J, scope: &Scope<J>, state: &J::Value) -> JsResult<J> {
    if let Err(error) = scope.wait_result(js.get(state, "replacing")).await {
        js.caught(error)?;
    }
    let release = js.get(state, "release")?;
    js.set(state, "release", &js.undefined())?;
    if !js.nullish(&release) {
        scope.wait_result(js.invoke(&release, &js.undefined(), &[])).await?;
    }
    Ok(js.undefined())
}
