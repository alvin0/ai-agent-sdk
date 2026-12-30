use super::{Failover, Switch, index};
use crate::js_glue::{Js, JsResult, Type, delegate};
use std::{cell::RefCell, rc::Rc};

use crate::composition::failover::member::{self, Projection};

type Prepared<J> = (u32, <J as Js>::Value);

struct Stream<J: Js> {
    failover: Rc<Failover<J>>,
    options: J::Value,
    context: J::Value,
    prepared: Option<Prepared<J>>,
    request: RefCell<Option<J::Value>>,
}

impl<J: Js> Failover<J> {
    pub(super) fn open(
        self: &Rc<Self>,
        options: J::Value,
        context: J::Value,
        prepared: Option<Prepared<J>>,
    ) -> JsResult<J> {
        let stream = Stream {
            failover: Rc::clone(self),
            options,
            context,
            prepared,
            request: RefCell::default(),
        };
        let prototype = self.js.get(&self.hooks, "asyncGeneratorPrototype")?;
        delegate::lazy(self.js, prototype, move |_| {
            Box::pin(async move { Rc::new(stream).start() })
        })
    }
}

impl<J: Js> Stream<J> {
    fn start(self: &Rc<Self>) -> JsResult<J> {
        let js = self.failover.js;
        let order = self
            .failover
            .order()?
            .into_iter()
            .map(|member| js.number(f64::from(member)))
            .collect::<Vec<_>>();
        let plan = js.record(&[("kind", js.string("failover")), ("order", js.array(&order)?)])?;
        let stream = Rc::clone(self);
        let open = js.function(move |[member, _, _]| stream.open(index(js, &member)?))?;
        let stream = Rc::clone(self);
        let transform = js.function(move |[chunk, member, _]| {
            let id = stream.failover.id(index(js, &member)?)?;
            tag(js, chunk, id)
        })?;
        let effects = self.effects()?;
        let host = js.record(&[("open", open), ("transform", transform), ("effects", effects)])?;
        self.failover
            .hook("modelAttemptStream", &[self.options.clone(), plan, host])
    }

    fn effects(self: &Rc<Self>) -> JsResult<J> {
        let js = self.failover.js;
        let stream = Rc::clone(self);
        let generation = js.function(move |[member, _, _]| {
            let member = index(js, &member)?;
            let generation = stream.failover.routes.borrow().generation(member);
            let request = stream.member_request(member)?;
            stream.request.replace(Some(request));
            Ok(js.number(generation))
        })?;
        let stream = Rc::clone(self);
        let succeed = js.function(move |[payload, _, _]| {
            let member = index(js, &js.get(&payload, "member")?)?;
            let generation = js.numeric(&js.get(&payload, "generation")?).unwrap_or(f64::NAN);
            stream.failover.routes.borrow_mut().succeed(member, generation);
            Ok(js.undefined())
        })?;
        let stream = Rc::clone(self);
        let eligible = js.function(move |[failure, _, _]| Ok(js.boolean(stream.failover.eligible(&failure))))?;
        let stream = Rc::clone(self);
        let trip = js.function(move |[payload, _, _]| {
            let member = index(js, &js.get(&payload, "member")?)?;
            let next = js.get(&payload, "next")?;
            let next = if js.nullish(&next) {
                None
            } else {
                Some(index(js, &next)?)
            };
            let failure = js.get(&payload, "failure")?;
            stream.failover.trip(Switch {
                provider: js.get(&stream.options, "provider")?,
                member,
                failure,
                next,
            })?;
            Ok(js.undefined())
        })?;
        js.record(&[
            ("generation", generation),
            ("succeed", succeed),
            ("eligible", eligible),
            ("trip", trip),
        ])
    }

    fn member_request(&self, index: u32) -> JsResult<J> {
        let js = self.failover.js;
        let member = self.failover.member(index)?;
        let request = js.object()?;
        js.spread(&request, self.options.clone())?;
        js.set(&request, "provider", &js.get(&member, "provider")?)?;
        let model = js.get(&member, "model")?;
        let model = if js.nullish(&model) {
            js.get(&self.options, "model")?
        } else {
            model
        };
        js.set(&request, "model", &model)?;
        let messages = js.get(&self.options, "messages")?;
        let history = self.history(messages, self.failover.id(index)?)?;
        js.set(&request, "messages", &history)?;
        Ok(request)
    }

    fn history(&self, messages: J::Value, id: J::Value) -> JsResult<J> {
        let js = self.failover.js;
        let changed = Rc::new(std::cell::Cell::new(false));
        let present = Rc::clone(&changed);
        let freeze = js.get(&self.failover.hooks, "freezeMessage")?;
        let project = js.function(move |[message, _, _]| {
            let source = js.get(&message, "source")?;
            if !js.equal(&js.get(&message, "role")?, &js.string("assistant"))
                || !js.equal(&js.get(&source, "kind")?, &js.string("model"))
                || js.is_undefined(&js.get(&source, "replayState")?)
            {
                return Ok(message);
            }
            present.set(true);
            let replay = untag(js, js.get(&source, "replayState")?, &id)?;
            let message_copy = js.object()?;
            js.spread(&message_copy, message)?;
            let projected = if js.is_undefined(&replay) {
                js.record(&[
                    ("kind", js.string("model")),
                    ("provider", js.get(&source, "provider")?),
                    ("model", js.get(&source, "model")?),
                ])?
            } else {
                copy_with(js, source, "replayState", replay)?
            };
            js.set(&message_copy, "source", &projected)?;
            js.invoke(&freeze, &js.undefined(), &[message_copy])
        })?;
        let projected = js.call(&messages, "map", &[project])?;
        Ok(if changed.get() { projected } else { messages })
    }

    fn open(&self, index: u32) -> JsResult<J> {
        let js = self.failover.js;
        let context = self.context.clone();
        let request = self.request.borrow().clone().unwrap_or_else(|| js.undefined());
        if let Some((prepared_index, prepared)) = &self.prepared
            && index == *prepared_index
        {
            return js.call(prepared, "stream", &[request, context]);
        }
        let member = self.failover.member(index)?;
        let prototype = js.get(&self.failover.hooks, "asyncGeneratorPrototype")?;
        delegate::lazy(js, prototype, move |scope| {
            Box::pin(async move {
                let adapter = js.get(&member, "adapter")?;
                let prepare = js.get(&adapter, "prepareCall")?;
                let args = [
                    js.get(&member, "provider")?,
                    js.get(&request, "model")?,
                    js.get(&request, "signal")?,
                    context.clone(),
                ];
                let call = js.invoke(&prepare, &adapter, &args)?;
                let prepared = scope.wait_result(Ok(call)).await?;
                js.call(&prepared, "stream", &[request, context])
            })
        })
    }
}

fn copy_with<J: Js>(js: J, value: J::Value, key: &str, replacement: J::Value) -> JsResult<J> {
    let result = js.object()?;
    js.spread(&result, value)?;
    js.set(&result, key, &replacement)?;
    Ok(result)
}

fn tag<J: Js>(js: J, chunk: J::Value, member: J::Value) -> JsResult<J> {
    if !js.equal(&js.get(&chunk, "type")?, &js.string("finish")) || js.is_undefined(&js.get(&chunk, "replayState")?) {
        return Ok(chunk);
    }
    let projected = js.object()?;
    js.spread(&projected, chunk.clone())?;
    let replay = js.object()?;
    js.spread(&replay, js.get(&chunk, "replayState")?)?;
    let response = js.get(&js.get(&chunk, "replayState")?, "response")?;
    let tagged = js.record(&member::wrap(member, response))?;
    js.set(&replay, "response", &tagged)?;
    js.set(&projected, "replayState", &replay)?;
    Ok(projected)
}

fn untag<J: Js>(js: J, replay: J::Value, id: &J::Value) -> JsResult<J> {
    if js.type_of(&replay) != Type::Object {
        return Ok(js.undefined());
    }
    let response = js.get(&replay, "response")?;
    let owned = js.type_of(&response) == Type::Object && js.equal(&js.get(&response, member::OWNER)?, id);
    let Projection::Restore(key) = member::projection(owned) else {
        return Ok(js.undefined());
    };
    let result = js.object()?;
    js.spread(&result, replay)?;
    js.set(&result, "response", &js.get(&response, key)?)?;
    Ok(result)
}
