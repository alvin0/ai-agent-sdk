use super::{BridgeTask, Cell, CompletionBatch, Js, JsResult, Rc, RefCell, Running};
use crate::js_glue::Type;
use crate::js_glue::{provider, task_iterator::IteratorState};
use std::rc::Weak;

type Cancel<V> = Rc<RefCell<Option<V>>>;

pub(super) struct Outlet<J: Js> {
    pub linked: Cell<bool>,
    pub signal: Cancel<J::Value>,
    pub receiver: Weak<IteratorState<J>>,
}

/// No host options object, JS emit functions, callback table or acknowledgement
/// function on this route. Consumer demand is recorded by the Rust iterator.
pub(in crate::js_glue) fn prepare_provider<J: Js>(
    js: J,
    (task, provider): (BridgeTask, provider::Operation<J>),
    (state, signal): (&Rc<IteratorState<J>>, Cancel<J::Value>),
    redirect: J::Value,
) -> JsResult<J, Rc<Running<J>>> {
    let mut running = owned(js, task)?;
    running.channel = provider.channel.clone();
    running.provider = Some(provider);
    running.outlet = Some(Outlet {
        linked: Cell::default(),
        signal,
        receiver: Rc::downgrade(state),
    });
    running.redirect = js.get_static(&redirect, "is")?;
    running.http = Some((js.null(), redirect));
    Ok(Rc::new(running))
}

pub(super) fn owned<J: Js>(js: J, task: BridgeTask) -> JsResult<J, Running<J>> {
    Ok(Running {
        js,
        channel: None,
        provider: None,
        outlet: None,
        redirect: js.undefined(),
        http: None,
        retry: None,
        lease: task.lease_callbacks,
        wire: None,
        owned: Rc::new(RefCell::new(Some(crate::provider_http::stream::Stream::new(task)))),
        host: js.undefined(),
        task: js.undefined(),
        options: js.undefined(),
        emit_one: js.undefined(),
        emit_many: js.undefined(),
        poll_direct: js.undefined(),
        complete_emit: js.undefined(),
        advance: None,
        advance_one: None,
        completions: RefCell::default(),
        ack: RefCell::default(),
        pending: RefCell::default(),
        pending_emits: RefCell::default(),
        bodies: RefCell::default(),
        errors: RefCell::default(),
        ready: CompletionBatch::new(js)?,
        local_reply: Default::default(),
        failure: RefCell::default(),
        disposed: Cell::default(),
    })
}

type HttpCapability<V> = Option<(V, V)>;

fn http_capability<J: Js>(js: J, args: &J::Value) -> JsResult<J, HttpCapability<J::Value>> {
    let http = js.get_static(args, "4")?;
    if js.is_undefined(&http) {
        Ok(None)
    } else {
        Ok(Some((http, js.get_static(args, "5")?)))
    }
}

pub(in crate::js_glue) fn prepare<J: Js>(
    js: J,
    args: J::Value,
    owned: Option<BridgeTask>,
) -> JsResult<J, Rc<Running<J>>> {
    let task = if owned.is_some() {
        js.undefined()
    } else {
        js.get(&args, "0")?
    };
    let host = js.get(&args, "1")?;
    let options = js.get(&args, "2")?;
    let redirect = js.get(&args, "3")?;
    let emit_one = js.get(&options, "onEmitOne")?;
    let (advance, advance_one, poll_direct) = advances(js, &task, &emit_one, owned.is_some())?;
    let complete_emit = if js.is_undefined(&poll_direct) {
        js.undefined()
    } else {
        js.get(&task, "completeEmit")?
    };
    let lease = owned.as_ref().is_some_and(|task| task.lease_callbacks);
    let wire = wire_ports(js, &options, lease)?;
    let channel = if lease {
        crate::js_glue::promise::Channel::new(js, js.get_static(&options, "awaitProviderEffect")?)?
    } else {
        None
    };
    let running = Rc::new(Running {
        retry: None,
        provider: None,
        outlet: None,
        http: http_capability(js, &args)?,
        js,
        task,
        lease,
        wire,
        channel,
        owned: Rc::new(RefCell::new(owned.map(crate::provider_http::stream::Stream::new))),
        host,
        redirect,
        emit_one,
        emit_many: js.get(&options, "onEmitMany")?,
        poll_direct,
        complete_emit,
        advance,
        advance_one,
        completions: RefCell::default(),
        ack: RefCell::default(),
        options,
        pending: RefCell::default(),
        pending_emits: RefCell::default(),
        bodies: RefCell::default(),
        errors: RefCell::default(),
        ready: CompletionBatch::new(js)?,
        local_reply: Default::default(),
        failure: RefCell::default(),
        disposed: Cell::default(),
    });
    running.initialize_ack()?;
    Ok(running)
}

type Advances<V> = (Option<V>, Option<V>, V);
fn advances<J: Js>(js: J, task: &J::Value, emit_one: &J::Value, owned: bool) -> JsResult<J, Advances<J::Value>> {
    let advance = if owned {
        js.undefined()
    } else {
        js.get_static(task, "advance")?
    };
    let advance = (js.type_of(&advance) == Type::Function).then_some(advance);
    let advance_one = if advance.is_some() {
        let method = js.get_static(task, "advanceOne")?;
        (js.type_of(&method) == Type::Function).then_some(method)
    } else {
        None
    };
    let poll_direct = if owned || js.is_undefined(emit_one) || advance.is_some() {
        js.undefined()
    } else {
        js.get(task, "pollDirect")?
    };
    Ok((advance, advance_one, poll_direct))
}

type WirePorts<V> = Option<(V, V)>;
fn wire_ports<J: Js>(js: J, options: &J::Value, lease: bool) -> JsResult<J, WirePorts<J::Value>> {
    // Only owned callback leases may expose a wire capability table.
    let wire = if lease {
        let decoder = js.get_static(options, "performWire")?;
        if js.is_undefined(&decoder) {
            None
        } else {
            Some((decoder, js.get_static(options, "ports")?))
        }
    } else {
        None
    };
    Ok(wire)
}
