use super::*;

fn complete<J: Js>(js: J, [author, reply, _]: [J::Value; 3]) -> JsResult<J> {
    if matches(js, &reply, "kind", "expired")? {
        let result = named(js, "timedOut")?;
        if !js.is_undefined(&author) {
            let [prepared, host] = js.read_slots(&author, ["prepared", "host"])?;
            prepare::from_body(js, &host, &prepared, &result)?;
        }
        Ok(result)
    } else {
        js.record_static(&[
            ("kind", js.string("result")),
            ("result", js.get_static(&reply, "value")?),
        ])
    }
}

pub(super) fn drive<J: Js>(js: J, [timer, invoke, author]: [J::Value; 3]) -> JsResult<J> {
    // Only a successful promise check transfers disposal to the reader.
    let mut transferred = false;
    let run = || {
        let pending = js.call_static(&timer, "read", &[invoke])?;
        if js.is_instance(&pending, &live(js, "Promise")?)? {
            transferred = true;
            let task = js.call_static(
                &pending,
                "then",
                &[bind_shared(js, "deadline-complete", &author, complete)?],
            )?;
            let finally = js.get_static(&task, "finally")?;
            js.invoke(&finally, &task, &[js.get_static(&timer, "dispose")?])
        } else {
            complete(js, [author, pending, js.undefined()])
        }
    };
    let result = run();
    if !transferred {
        js.call_static(&timer, "dispose", &[])?;
    }
    result
}
