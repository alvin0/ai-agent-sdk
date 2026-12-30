use super::{copilot_http::Http, generation::default};
use crate::composition::credentials::{self, Admission, Flight, TokenCache};
use crate::js_glue::{
    Js, JsResult,
    callback::bind_callback,
    promise::{adopt, promise},
};
use std::{cell::RefCell, rc::Rc, slice::from_ref};

// Keep the exchange ticket and completed entry in Rust. The JS receiver
// retains callbacks and the shared promise so a pending user operation can
// form a collectable cycle. Never borrow across a getter or a clock call.
pub(super) struct Cache<V> {
    tokens: RefCell<TokenCache<Rc<Entry<V>>>>,
    margin: f64,
}
struct Entry<V> {
    token: V,
    revision: V,
    api: V,
}

pub(super) fn create<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let (state, cache) = prepare(js, options, hooks)?;
    let invalidation = Rc::clone(&cache);
    let acquire = js.function5(move |[state, source, operation, context, _]| {
        adopt(js, || admit(js, &cache, state, [source, operation, context]))
    })?;
    let acquire = js.bind_private(&acquire, &[js.undefined(), state])?;
    let invalidate = js.function(move |_| {
        invalidation.tokens.borrow_mut().invalidate();
        Ok(js.undefined())
    })?;
    js.record_static(&[("acquire", acquire), ("invalidate", invalidate)])
}

type Prepared<V> = (V, Rc<Cache<V>>);

pub(super) fn prepare<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J, Prepared<J::Value>> {
    let provider = default(js, js.get_static(&options, "providerId")?, || {
        js.get_static(&hooks, "provider")
    })?;
    let now = js.get_static(&options, "now")?;
    let margin = js.get_static(&options, "marginMs")?;
    let margin = if js.is_undefined(&margin) {
        js.get_static(&hooks, "margin")?
    } else {
        http(js, &hooks)?.positive(margin, js.string("marginMs"))?
    };
    let cache = Rc::new(Cache {
        tokens: RefCell::default(),
        margin: js.numeric(&margin).unwrap_or(f64::NAN),
    });
    let state = js.record_static(&[
        ("options", options),
        ("hooks", hooks),
        ("provider", provider),
        ("now", now),
    ])?;
    Ok((state, cache))
}

fn fresh<J: Js>(js: J, state: &J::Value, api: &J::Value, margin: f64) -> JsResult<J, bool> {
    let now = js.get_static(state, "now")?;
    let time = if js.nullish(&now) {
        js.call_static(&js.global_value("Date")?, "now", &[])?
    } else {
        js.invoke(&now, &js.undefined(), &[])?
    };
    let expiry = js.get_static(api, "expiresAtMs")?;
    let refresh = js.get_static(api, "refreshInSeconds")?;
    let number = |v: &J::Value| js.numeric(v).unwrap_or(f64::NAN);
    Ok(!credentials::exchange_due(
        number(&expiry),
        (!js.is_undefined(&refresh)).then(|| number(&refresh)),
        number(&time),
        margin,
    ))
}

pub(super) fn admit<J: Js>(
    js: J,
    cache: &Rc<Cache<J::Value>>,
    state: J::Value,
    [source, operation, context]: [J::Value; 3],
) -> JsResult<J> {
    js.call_static(&js.get_static(&operation, "signal")?, "throwIfAborted", &[])?;
    let hooks = js.get_static(&state, "hooks")?;
    let github = super::copilot_router::require_token(
        js,
        &js.get_static(&source, "file")?,
        js.get_static(&source, "label")?,
        &hooks,
    )?;
    let cached = cache.tokens.borrow().entry().cloned();
    let decision = credentials::admit(
        cached,
        |entry| {
            Ok(js.equal(&entry.token, &js.get_static(&github, "token")?)
                && js.equal(&entry.revision, &js.get_static(&source, "revision")?)
                && fresh(js, &state, &entry.api, cache.margin)?)
        },
        || {
            let shared = js.get_static(&state, "inflight")?;
            let matches = !js.is_undefined(&shared)
                && js.equal(
                    &js.get_static(&state, "inflightToken")?,
                    &js.get_static(&github, "token")?,
                );
            Ok::<_, J::Error>(matches.then_some(shared))
        },
    )?;
    let result = match decision {
        Admission::Reuse(entry) => return Ok(entry.api.clone()),
        Admission::Join(shared) => shared,
        Admission::Refresh => {
            let slot = cache.tokens.borrow_mut().start();
            let result = exchange(
                js,
                Rc::clone(cache),
                slot,
                [state.clone(), source, context, github.clone()],
            )?;
            js.set_static(&state, "inflight", &result)?;
            js.set_static(&state, "inflightToken", &js.get_static(&github, "token")?)?;
            result
        }
    };
    http(js, &hooks)?.race(result, js.get_static(&operation, "signal")?, js.undefined())
}

fn exchange<J: Js>(
    js: J,
    cache: Rc<Cache<J::Value>>,
    slot: Flight,
    [state, source, context, github]: [J::Value; 4],
) -> JsResult<J> {
    promise(js, move |scope| async move {
        let entry = cache.tokens.borrow().entry().cloned();
        let pending = fetch_token(js, [&state, &context, &github], entry.as_deref());
        let result = scope.wait_result(pending).await.and_then(|api| {
            if cache.tokens.borrow().current(slot) {
                let entry = Entry {
                    api: api.clone(),
                    token: js.get_static(&github, "token")?,
                    revision: js.get_static(&source, "revision")?,
                };
                cache.tokens.borrow_mut().publish(slot, Rc::new(entry));
            }
            Ok(api)
        });
        if cache.tokens.borrow().current(slot) {
            js.set_static(&state, "inflight", &js.undefined())?;
            js.set_static(&state, "inflightToken", &js.undefined())?;
        }
        result
    })
}

fn fetch_token<J: Js>(js: J, [state, context, github]: [&J::Value; 3], entry: Option<&Entry<J::Value>>) -> JsResult<J> {
    let held = match entry {
        Some(previous) => js.get_static(&previous.api, "token")?,
        None => js.undefined(),
    };
    if js.nullish(context) {
        return send(js, state, github.clone(), held);
    }
    let hooks = js.get_static(state, "hooks")?;
    let work = js.record_static(&[("state", state.clone()), ("github", github.clone()), ("held", held)])?;
    let fetch = bind_callback(js, &work, move |[work, _, _]| {
        send(
            js,
            &js.get_static(&work, "state")?,
            js.get_static(&work, "github")?,
            js.get_static(&work, "held")?,
        )
    })?;
    js.call_static(
        &hooks,
        "observeCredentialOperation",
        &[
            context.clone(),
            js.get_static(state, "provider")?,
            js.string("refresh"),
            fetch,
        ],
    )
}
fn send<J: Js>(js: J, state: &J::Value, github: J::Value, held: J::Value) -> JsResult<J> {
    let options = js.get_static(state, "options")?;
    let hooks = js.get_static(state, "hooks")?;
    let request = js.object()?;
    js.spread(&request, options.clone())?;
    if !js.is_undefined(&held) {
        let secrets = default(js, js.get_static(&options, "additionalSecrets")?, || js.array(&[]))?;
        let secrets = crate::js_glue::iterable::collect(js, &secrets)?;
        js.call_static(&secrets, "push", &[held])?;
        js.set_static(&request, "additionalSecrets", &secrets)?;
    }
    let signal = signal(js, &options, &hooks)?;
    js.set_static(&request, "signal", &signal)?;
    super::copilot_exchange::run(js, [github, request], js.call_static(&hooks, "exchangeHooks", &[])?)
}

pub(super) fn signal<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let controller = js.new_instance("AbortController", &[])?;
    let timeout = default(js, js.get_static(options, "requestTimeoutMs")?, || {
        js.get_static(hooks, "timeout")
    })?;
    let timeout = http(js, hooks)?.positive(timeout, js.string("requestTimeoutMs"))?;
    let deadline = js.call_static(&js.global_value("AbortSignal")?, "timeout", &[timeout])?;
    let state = js.array(&[controller.clone(), deadline.clone()])?;
    let cancel = bind_callback(js, &state, move |[state, _, _]| {
        let reason = js.get_static(&js.get(&state, "1")?, "reason")?;
        js.call_static(&js.get_static(&state, "0")?, "abort", from_ref(&reason))
    })?;
    js.listen(&deadline, &cancel)?;
    js.get_static(&controller, "signal")
}

fn http<J: Js>(js: J, hooks: &J::Value) -> JsResult<J, Http<J>> {
    Ok(Http {
        js,
        hooks: js.get_static(hooks, "httpHooks")?,
    })
}
