use super::{Js, JsResult, Type, freeze};
use crate::js_glue::{callback::callback_with, iterable, promise::promise, sync_policy::overlay};
use std::{cell::RefCell, rc::Rc};

pub(super) fn create<J: Js>(js: J, options: &J::Value, hooks: J::Value) -> JsResult<J> {
    let sections = js.get(options, "sections")?;
    let history = js.get(options, "history")?;
    let logger = js.get(options, "logger")?;
    let guard = js.get(options, "guard")?;
    let max_bytes = js.get(options, "maxTextBytes")?;
    let scope = js.get(options, "scope")?;
    let scope = if js.nullish(&scope) {
        js.record(&[("agentId", js.undefined()), ("conversationId", js.undefined())])?
    } else {
        scope
    };
    let state = js.record(&[
        ("sections", sections),
        ("history", history),
        ("logger", logger),
        ("guard", guard),
        (
            "maxBytes",
            if js.nullish(&max_bytes) {
                js.number(f64::from(
                    crate::agent_definition::context_constants::MAX_CONTEXT_SECTION_TEXT_BYTES,
                ))
            } else {
                max_bytes
            },
        ),
        ("scope", freeze(js, scope)?),
        ("live", js.new_instance("Map", &[])?),
        ("adopted", js.new_instance("Set", &[])?),
        ("hooks", hooks),
    ])?;
    callback_with(js, &state, |js, state, args| {
        let argument = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        let run = Rc::new(Reconcile {
            js,
            state,
            step: argument(0),
            touches: argument(1),
            signal: argument(2),
            next: RefCell::new(js.undefined()),
            message: RefCell::new(js.undefined()),
            error: RefCell::new(js.undefined()),
        });
        run.start()
    })
}

struct Reconcile<J: Js> {
    js: J,
    state: J::Value,
    step: J::Value,
    touches: J::Value,
    signal: J::Value,
    next: RefCell<J::Value>,
    message: RefCell<J::Value>,
    error: RefCell<J::Value>,
}

impl<J: Js> Reconcile<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.get("hooks")?, key)?, &js.undefined(), args)
    }

    fn section(&self, index: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(&js.global_value("Reflect")?, "get", &[self.get("sections")?, index])
    }

    fn start(self: Rc<Self>) -> JsResult<J> {
        let js = self.js;
        let callbacks = js.object()?;
        for name in [
            "aborted",
            "sectionId",
            "generation",
            "tracked",
            "adopt",
            "save",
            "surface",
            "resolve",
            "field",
            "retraction",
            "warn",
            "message",
            "append",
        ] {
            let state = Rc::clone(&self);
            js.set(
                &callbacks,
                name,
                &js.function(move |[payload, _, _]| state.effect(name, payload))?,
            )?;
        }
        self.hook(
            "agentDefinitionTask",
            &[
                js.string("contextReconcile"),
                js.record(&[
                    ("count", js.get(&self.get("sections")?, "length")?),
                    ("maxBytes", self.get("maxBytes")?),
                ])?,
                callbacks,
                js.record(&[("opaqueErrors", js.boolean(true))])?,
            ],
        )
    }

    fn effect(self: &Rc<Self>, name: &str, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "aborted" => js.get(&self.signal, "aborted"),
            "sectionId" => js.get(&self.section(payload)?, "id"),
            "generation" => js.call(&self.get("history")?, "generation", &[]),
            "tracked" => js.record(&[
                (
                    "adopted",
                    js.call(&self.get("adopted")?, "has", std::slice::from_ref(&payload))?,
                ),
                ("live", js.call(&self.get("live")?, "get", &[payload])?),
            ]),
            "adopt" => {
                js.call(&self.get("adopted")?, "add", &[payload])?;
                Ok(js.undefined())
            }
            "save" => {
                let id = js.get(&payload, "0")?;
                let node = js.get(&payload, "1")?;
                if js.type_of(&node) == Type::Null {
                    js.call(&self.get("live")?, "delete", &[id])?;
                } else {
                    js.call(&self.get("live")?, "set", &[id, node])?;
                }
                Ok(js.undefined())
            }
            "surface" => self.surface(&payload),
            "resolve" => self.resolve(payload),
            "field" => {
                let next = self.next.borrow().clone();
                let value = js.call(&js.global_value("Reflect")?, "get", &[next, payload])?;
                Ok(if js.type_of(&value) == Type::String {
                    value
                } else {
                    js.null()
                })
            }
            "retraction" => js.get(&self.section(payload)?, "retractionText"),
            "warn" => self.warn(&payload),
            "message" => self.stage_message(&payload),
            "append" => self.append(payload),
            _ => Err(js.error("Error", "Unknown context reconciliation effect")),
        }
    }

    fn stage_message(&self, payload: &J::Value) -> JsResult<J> {
        let js = self.js;
        let message = self.hook(
            "createUserMessage",
            &[js.record(&[
                (
                    "source",
                    js.record(&[("kind", js.string("app")), ("producer", js.get(payload, "producer")?)])?,
                ),
                (
                    "content",
                    js.array(&[js.record(&[("type", js.string("text")), ("text", js.get(payload, "text")?)])?])?,
                ),
            ])?],
        )?;
        self.message.replace(message);
        Ok(js.undefined())
    }

    fn resolve(self: &Rc<Self>, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        let index = js.get(&payload, "index")?;
        let current = js.get(&payload, "current")?;
        let name = js.get(&payload, "name")?;
        let state = Rc::clone(self);
        let pending = promise(js, |scope| async move {
            scope.checkpoint().await?;
            let current = if js.nullish(&current) { js.undefined() } else { current };
            let input = js.record(&[
                ("signal", state.signal.clone()),
                ("step", state.step.clone()),
                ("touches", state.touches.clone()),
                ("scope", state.get("scope")?),
                ("current", current),
            ])?;
            scope
                .wait_result(js.call(&state.section(index)?, "resolve", &[input]))
                .await
        })?;
        let guard = self.get("guard")?;
        let state = Rc::clone(self);
        promise(js, |scope| async move {
            let result = if js.nullish(&guard) {
                Ok(pending)
            } else {
                js.invoke(&guard, &js.undefined(), &[pending, name])
            };
            match scope.wait_result(result).await {
                Ok(next) => {
                    let present = !js.is_undefined(&next);
                    state.next.replace(next);
                    Ok(js.boolean(present))
                }
                Err(error) => {
                    let value = js.caught(error)?;
                    state.error.replace(value.clone());
                    Err(js.throw(value))
                }
            }
        })
    }

    fn surface(&self, producer: &J::Value) -> JsResult<J> {
        let js = self.js;
        let surface = js.call(&self.get("history")?, "surface", &[])?;
        let mut rows = Vec::new();
        for row in js.elements(&surface)? {
            let seq = js.get(&row, "seq")?;
            let message = js.get(&row, "message")?;
            if !js.equal(&js.get(&js.get(&message, "source")?, "kind")?, &js.string("app"))
                || !js.equal(&js.get(&js.get(&message, "source")?, "producer")?, producer)
            {
                continue;
            }
            let text = self.message_text(&message)?;
            rows.push(js.record(&[("seq", seq), ("text", text)])?);
        }
        js.array(&rows)
    }

    fn message_text(&self, message: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut parts = Vec::new();
        iterable::for_each(js, &js.get(message, "content")?, |block| {
            if js.equal(&js.get(&block, "type")?, &js.string("text")) {
                parts.push(js.get(&block, "text")?);
            }
            Ok(())
        })?;
        js.call(&js.array(&parts)?, "join", &[js.string("")])
    }

    fn warning_fields(&self, mut fields: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.has(&fields, "error")? {
            fields = overlay(js, fields)?;
            let error = self.error.borrow().clone();
            let message = if js.is_instance(&error, &js.global_value("Error")?)? {
                js.get(&error, "message")?
            } else {
                js.global_call("String", &[error])?
            };
            js.set(&fields, "error", &message)?;
        }
        Ok(fields)
    }

    fn warn(&self, payload: &J::Value) -> JsResult<J> {
        let js = self.js;
        let logger = self.get("logger")?;
        if !js.is_undefined(&logger) {
            let fields = self.warning_fields(js.get(payload, "1")?)?;
            js.call(&logger, "warn", &[js.get(payload, "0")?, fields])?;
        }
        Ok(js.undefined())
    }

    fn append(&self, previous: J::Value) -> JsResult<J> {
        let js = self.js;
        let message = self.message.borrow().clone();
        let entry = js.record(&[("kind", js.string("user")), ("message", message)])?;
        let projection = if js.type_of(&previous) == Type::Null {
            js.undefined()
        } else {
            js.record(&[
                ("op", js.string("replace")),
                ("from", previous.clone()),
                ("to", previous.clone()),
                ("targets", js.array(&[previous])?),
            ])?
        };
        js.get(&js.call(&self.get("history")?, "append", &[entry, projection])?, "seq")
    }
}
