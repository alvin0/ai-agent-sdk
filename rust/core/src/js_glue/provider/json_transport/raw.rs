use super::{Js, JsResult, Type, execute, open, promise, session};
use crate::js_glue::{callback::callback_with, delegate, promise::Scope};
use std::{cell::Cell, rc::Rc};

pub(in crate::js_glue::provider) fn raw<J: Js>(js: J, args: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let factory = js.get(&hooks, "asyncGenerator")?;
    let prototype = js.call(
        &js.global_value("Object")?,
        "getPrototypeOf",
        &[js.get(&factory, "prototype")?],
    )?;
    delegate::lazy(js, prototype, move |_| Box::pin(async move { start(js, args, hooks) }))
}

fn start<J: Js>(js: J, [input, use_session, runtime]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let callbacks = js.new_instance("Map", &[])?;
    let pipeline = js.record(&[("raw", js.boolean(true))])?;
    let bridge = open::open(js, [input.clone(), pipeline, callbacks.clone()], hooks)?;
    let state = js.record(&[
        ("input", input),
        ("use", use_session),
        ("bridge", bridge.clone()),
        ("decoder", js.new_instance("AbortController", &[])?),
        ("evidence", js.object()?),
    ])?;
    let decode = callback_with(js, &state, |js, state, args| {
        let payload = args.first().cloned().unwrap_or_else(|| js.undefined());
        let signal = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        promise(js, move |scope| decode_raw(js, scope, state, [payload, signal]))
    })?;
    js.call(&callbacks, "set", &[js.string("decodeRaw"), decode])?;
    let stream = iterator(js, execute(js, &runtime, &bridge, "stream")?)?;
    let driver = Rc::new(Driver {
        js,
        state,
        stream,
        callbacks,
        closed: Cell::new(false),
    });
    let running = Rc::clone(&driver);
    let next = js.function(move |_| {
        let driver = Rc::clone(&running);
        promise(js, move |scope| async move { driver.next(&scope).await })
    })?;
    let stopping = Rc::clone(&driver);
    let close = js.function(move |[value, _, _]| {
        let driver = Rc::clone(&stopping);
        promise(js, move |scope| async move {
            let value = scope.wait_result(Ok(value)).await;
            driver.close(&scope).await?;
            frame(js, true, value?)
        })
    })?;
    let throw = js.function(move |[error, _, _]| {
        let driver = Rc::clone(&driver);
        promise(js, move |scope| async move {
            driver.close(&scope).await?;
            Err(js.throw(error))
        })
    })?;
    let wrapper = js.record(&[("next", next), ("return", close), ("throw", throw)])?;
    let iterate = callback_with(js, &wrapper, |_, wrapper, _| Ok(wrapper))?;
    js.call(
        &js.global_value("Reflect")?,
        "set",
        &[wrapper.clone(), symbol(js)?, iterate],
    )?;
    Ok(wrapper)
}

async fn decode_raw<J: Js>(js: J, scope: Scope<J>, state: J::Value, [payload, signal]: [J::Value; 2]) -> JsResult<J> {
    let decoder = js.get(&state, "decoder")?;
    let abort = callback_with(js, &js.array(&[decoder, signal.clone()])?, |js, data, _| {
        js.call(
            &js.get(&data, "0")?,
            "abort",
            &[js.get(&js.get(&data, "1")?, "reason")?],
        )
    })?;
    js.listen(&signal, &abort)?;
    let result = read(js, &scope, &state, &payload).await;
    js.unlisten(&signal, &abort)?;
    result
}

async fn read<J: Js>(js: J, scope: &Scope<J>, state: &J::Value, payload: &J::Value) -> JsResult<J> {
    let evidence = js.get(state, "evidence")?;
    let mut source = js.get(state, "source")?;
    if js.is_undefined(&source) {
        let bridge = js.get(state, "bridge")?;
        let input = js.get(state, "input")?;
        let decoder = js.get(state, "decoder")?;
        let signal = js.combine_abort_signals(&[js.get(&bridge, "signal")?, js.get(&decoder, "signal")?])?;
        let session = session(js, (&bridge, &input), payload, (&evidence, signal, true))?;
        let iterable = js.invoke(&js.get(state, "use")?, &js.undefined(), &[session])?;
        source = iterator(js, iterable)?;
        js.set(state, "source", &source)?;
    }
    let next = scope.wait_result(Ok(js.call(&source, "next", &[])?)).await?;
    js.set(state, "next", &next)?;
    let result = js.record(&[("done", js.boolean(is_done(js, &next)?))])?;
    js.spread(&result, js.get(&evidence, "reported")?)?;
    js.spread(&result, js.get(&evidence, "outcome")?)?;
    Ok(result)
}

struct Driver<J: Js> {
    js: J,
    state: J::Value,
    stream: J::Value,
    callbacks: J::Value,
    closed: Cell<bool>,
}

impl<J: Js> Driver<J> {
    async fn next(&self, scope: &Scope<J>) -> JsResult<J> {
        let result = self.advance(scope).await;
        if result.is_err() {
            self.close(scope).await?;
        }
        result
    }

    async fn advance(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        loop {
            let signal = scope.wait_result(Ok(js.call(&self.stream, "next", &[])?)).await?;
            if js.truthy(&js.get(&signal, "done")?) {
                self.close(scope).await?;
                return frame(js, true, js.undefined());
            }
            let next = js.get(&self.state, "next")?;
            if !js.is_undefined(&next) && !is_done(js, &next)? {
                let value = scope.wait_result(Ok(js.get(&next, "value")?)).await?;
                return frame(js, false, value);
            }
        }
    }

    async fn close(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        if self.closed.replace(true) {
            return Ok(());
        }
        let js = self.js;
        let returned = self.return_sources(scope).await;
        js.call(&self.callbacks, "delete", &[js.string("decodeRaw")])?;
        let bridge = js.get(&self.state, "bridge")?;
        scope.wait_result(Ok(js.call(&bridge, "close", &[])?)).await?;
        returned
    }

    async fn return_sources(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.js;
        scope.wait_result(Ok(js.opt_call(&self.stream, "return", &[])?)).await?;
        js.call(&js.get(&self.state, "decoder")?, "abort", &[])?;
        let next = js.get(&self.state, "next")?;
        let source = js.get(&self.state, "source")?;
        if (!js.is_undefined(&next) && is_done(js, &next)?) || js.is_undefined(&js.opt_get(&source, "return")?) {
            return Ok(());
        }
        let close = callback_with(js, &source, |js, source, _| js.opt_call(&source, "return", &[]))?;
        let pending = js.call(
            &js.call(&js.global_value("Promise")?, "resolve", &[])?,
            "then",
            &[close],
        )?;
        js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        Ok(())
    }
}

fn symbol<J: Js>(js: J) -> JsResult<J> {
    js.iterator_key(true)
}

fn iterator<J: Js>(js: J, iterable: J::Value) -> JsResult<J> {
    let method = js.call(&js.global_value("Reflect")?, "get", &[iterable.clone(), symbol(js)?])?;
    js.invoke(&method, &iterable, &[])
}

fn is_done<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    let done = js.get(value, "done")?;
    Ok(js.type_of(&done) == Type::Boolean && js.truthy(&done))
}

fn frame<J: Js>(js: J, done: bool, value: J::Value) -> JsResult<J> {
    js.record(&[("done", js.boolean(done)), ("value", value)])
}
