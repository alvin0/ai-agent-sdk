use crate::composition::{credential_definition::Kind, facade_constants::CREDENTIAL_CAPABILITY_API_VERSION};
use crate::js_glue::{Js, JsResult, callback::bind_shared, promise::promise};
use std::slice::from_ref;

pub(super) fn store<J: Js>(js: J, method: &str, initial: J::Value, hooks: J::Value) -> JsResult<J> {
    if method == "providerMemoryAuth" {
        return legacy(js, initial);
    }
    let initial = clone(js, initial)?;
    // A previous provider or core facade may not supply the direct capability.
    let runtime = js.get_static(&hooks, "runtime")?;
    let runner = if js.is_undefined(&runtime) {
        js.undefined()
    } else {
        let bridge = js.invoke(&runtime, &js.undefined(), &[])?;
        js.get_static(&bridge, "runCoreCapabilityAsync")?
    };
    // Older peers (and providers without the host materializer) use the
    // original direct or capability-store construction below.
    if !js.is_undefined(&runner) && js.owns_slot(&hooks, "materializeMemoryStore")? {
        let template = super::cached_default(js, &hooks, "credentialTemplate", || {
            js.freeze_object(js.record_static(&[
                ("kind", js.string(Kind::Store.name())),
                ("apiVersion", js.number(f64::from(CREDENTIAL_CAPABILITY_API_VERSION))),
                ("id", js.get_static(&hooks, "id")?),
                ("label", js.string("<memory>")),
                ("revision", js.number(0.0)),
                ("read", js.entry("memoryCredentials.loggedRead", logged_read)?),
                ("commit", js.entry("memoryCredentials.loggedCommit", logged_commit)?),
            ])?)
        })?;
        return js.call_static(&hooks, "materializeMemoryStore", &[template, initial, runner]);
    }
    let state = js.record_static(&[
        ("file", initial),
        ("revision", js.number(0.0)),
        ("hooks", hooks.clone()),
        ("runner", runner.clone()),
    ])?;
    let id = js.get_static(&hooks, "id")?;
    let label = js.string("<memory>");
    if js.is_undefined(&runner) {
        let definition = js.record_static(&[
            ("id", id),
            ("label", label),
            ("read", bind_shared(js, "memoryCredentials.read", &state, read)?),
            ("commit", bind_shared(js, "memoryCredentials.commit", &state, commit)?),
        ])?;
        return js.call_static(&hooks, "defineCredentialStore", &[definition]);
    }
    // Both methods and the metadata come from the SDK. No user definition
    // needs descriptor capture, rebinding or validation.
    let store = js.record_static(&[
        ("kind", js.string(Kind::Store.name())),
        ("apiVersion", js.number(f64::from(CREDENTIAL_CAPABILITY_API_VERSION))),
        ("id", id),
        ("label", label),
        (
            "read",
            bind_shared(js, "memoryCredentials.loggedRead", &state, logged_read)?,
        ),
        (
            "commit",
            bind_shared(js, "memoryCredentials.loggedCommit", &state, logged_commit)?,
        ),
    ])?;
    js.freeze_object(store)
}

fn logged_read<J: Js>(js: J, [state, options, _]: [J::Value; 3]) -> JsResult<J> {
    run(js, state, options, None)
}

fn logged_commit<J: Js>(js: J, [state, input, options]: [J::Value; 3]) -> JsResult<J> {
    run(js, state, options, Some(input))
}

fn run<J: Js>(js: J, state: J::Value, options: J::Value, input: Option<J::Value>) -> JsResult<J> {
    let logger = js.get_static(&options, "logger")?;
    let signal = js.get_static(&options, "signal")?;
    let runner = js.get_static(&state, "runner")?;
    let (name, invoke) = if let Some(input) = input {
        let method = js.entry("memoryCredentials.commit", commit)?;
        (
            "commit",
            js.call_static(&method, "bind", &[js.undefined(), state, input, options])?,
        )
    } else {
        let method = js.entry("memoryCredentials.read", read)?;
        (
            "read",
            js.call_static(&method, "bind", &[js.undefined(), state, options])?,
        )
    };
    let operation = js.record_static(&[("family", js.string("core-credential")), ("name", js.string(name))])?;
    js.invoke(&runner, &js.undefined(), &[logger, operation, signal, invoke])
}

fn read<J: Js>(js: J, [state, operation, _]: [J::Value; 3]) -> JsResult<J> {
    promise(js, |_| async move {
        js.call(&js.get(&operation, "signal")?, "throwIfAborted", &[])?;
        let file = js.get(&state, "file")?;
        if js.is_undefined(&file) {
            return Ok(file);
        }
        js.record(&[("value", clone(js, file)?), ("revision", revision(js, &state)?)])
    })
}

fn commit<J: Js>(js: J, [state, input, operation]: [J::Value; 3]) -> JsResult<J> {
    promise(js, |_| async move {
        write(js, &state, input, js.get(&operation, "signal")?)
    })
}

fn legacy<J: Js>(js: J, initial: J::Value) -> JsResult<J> {
    let state = js.record(&[("file", initial)])?;
    let read = bind_shared(js, "memoryLegacy.read", &state, |js, [state, _, _]| {
        js.call(&js.global_value("Promise")?, "resolve", &[js.get(&state, "file")?])
    })?;
    let write = bind_shared(js, "memoryLegacy.write", &state, |js, [state, input, _]| {
        js.set(&state, "file", &input)?;
        js.call(&js.global_value("Promise")?, "resolve", &[])
    })?;
    js.record(&[("location", js.string("<memory>")), ("read", read), ("write", write)])
}

fn clone<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.is_undefined(&value) {
        return Ok(value);
    }
    js.global_call("structuredClone", &[value])
}

fn revision<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    js.global_call("String", &[js.get(state, "revision")?])
}

fn write<J: Js>(js: J, state: &J::Value, input: J::Value, signal: J::Value) -> JsResult<J> {
    js.call(&signal, "throwIfAborted", &[])?;
    let expected = if js.is_undefined(&js.get(state, "file")?) {
        js.null()
    } else {
        revision(js, state)?
    };
    if !js.equal(&js.get(&input, "expectedRevision")?, &expected) {
        let hooks = js.get(state, "hooks")?;
        let error = js.construct(
            &js.get(&hooks, "AgentSdkError")?,
            &[js.get(&hooks, "conflictMessage")?, js.get(&hooks, "conflictCode")?],
        )?;
        return Err(js.throw(error));
    }
    let value = js.get(&input, "value")?;
    let cloned = js.global_call("structuredClone", from_ref(&value))?;
    js.set(state, "file", &cloned)?;
    let next = js.numeric(&js.get(state, "revision")?).unwrap_or_default() + 1.0;
    js.set(state, "revision", &js.number(next))?;
    js.record(&[("revision", revision(js, state)?)])
}
