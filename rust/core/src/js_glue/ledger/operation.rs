use super::{Js, JsResult, Ledger, Value, from_host, json};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub(super) struct Operation<J: Js> {
    pub(super) id: Value,
    pub(super) kind: String,
    pub(super) name: String,
    pub(super) span: Option<J::Value>,
    pub(super) started_monotonic: f64,
    data: RefCell<Option<J::Value>>,
    pub(super) slot: u32,
    pub(super) error: RefCell<Option<J::Value>>,
}

pub(super) struct Operations<J: Js> {
    rows: Vec<Rc<Operation<J>>>,
    indexes: HashMap<String, usize>,
    unusual_ids: Vec<(J::Value, usize)>,
}

impl<J: Js> Default for Operations<J> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            indexes: HashMap::new(),
            unusual_ids: Vec::new(),
        }
    }
}

impl<J: Js> Operations<J> {
    fn get(&self, js: J, id: &J::Value, key: &Value) -> Option<Rc<Operation<J>>> {
        let index = if let Some(key) = key.as_str() {
            self.indexes.get(key).copied()
        } else {
            self.unusual_ids
                .iter()
                .find_map(|(prior, index)| same_map_key(js, prior, id).then_some(*index))
        }?;
        self.rows.get(index).cloned()
    }

    fn insert(&mut self, id: J::Value, key: &Value, operation: Rc<Operation<J>>) {
        let index = self.rows.len();
        if let Some(key) = key.as_str() {
            self.indexes.insert(key.into(), index);
        } else {
            self.unusual_ids.push((id, index));
        }
        self.rows.push(operation);
    }

    pub(super) fn at(&self, index: usize) -> Option<Rc<Operation<J>>> {
        self.rows.get(index).cloned()
    }

    pub(super) fn rows(&self) -> &[Rc<Operation<J>>] {
        &self.rows
    }
}

fn same_map_key<J: Js>(js: J, a: &J::Value, b: &J::Value) -> bool {
    js.equal(a, b) || (js.numeric(a).is_some_and(f64::is_nan) && js.numeric(b).is_some_and(f64::is_nan))
}

impl<J: Js> Ledger<J> {
    pub(super) fn start_operation(&self, kind: J::Value, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let input = self.default_operation_input(input)?;
        let kind_fact = self.string_fact(&kind)?;
        let mut id = js.undefined();
        let mut key = Value::Null;
        let mut id_fact = Value::Null;
        let mut operation = None;
        self.run("ledgerStart", kind_fact.clone(), |step, payload| match step {
            "kind" => from_host(js, self.display(&kind)?),
            "id" => {
                id = self.fallback(js.get_static(&input, "operationId")?, || {
                    self.hook("createOperationId", &[])
                })?;
                id_fact = from_host(js, id.clone())?;
                if js.type_of(&id) == crate::js_glue::Type::String {
                    key = id_fact.clone();
                }
                Ok(id_fact.clone())
            }
            "has" => Ok(Value::Bool(self.owned.operations.borrow().get(js, &id, &key).is_some())),
            "reserveTool" => {
                let limit = self.owned.max_tool_calls.get();
                let reserved = self.owned.lifecycle.borrow_mut().reserve_tool(limit);
                Ok(if reserved { Value::Null } else { json!(limit) })
            }
            "open" => {
                let kind = kind_fact.as_str().unwrap_or_default();
                operation = Some(Rc::new(self.open_operation(
                    &input,
                    (&id, id_fact.clone()),
                    (kind, payload.as_str().unwrap_or_default()),
                )?));
                Ok(Value::Null)
            }
            "commit" => {
                let entry = self.opened_operation(&operation)?;
                self.owned
                    .operations
                    .borrow_mut()
                    .insert(id.clone(), &key, Rc::clone(entry));
                Ok(Value::Null)
            }
            _ => {
                let entry = self.opened_operation(&operation)?;
                self.emit_opened(entry)?;
                Ok(Value::Null)
            }
        })?;
        Ok(id)
    }

    fn emit_opened(&self, operation: &Operation<J>) -> JsResult<J, ()> {
        match operation.data.take() {
            Some(data) => self.emit_operation(operation, "start", data),
            None => self.reserve_sequence(),
        }
    }

    fn opened_operation<'a>(&self, operation: &'a Option<Rc<Operation<J>>>) -> JsResult<J, &'a Rc<Operation<J>>> {
        operation
            .as_ref()
            .ok_or_else(|| self.js.error("Error", "Expected an open ledger operation"))
    }

    fn open_operation(
        &self,
        input: &J::Value,
        (id, id_fact): (&J::Value, Value),
        (kind, name): (&str, &str),
    ) -> JsResult<J, Operation<J>> {
        let js = self.js;
        let [started, monotonic] = self.clock()?;
        let span = if self.owned.observes.get() {
            Some(self.open_operation_span(input, name, [started, monotonic.clone()])?)
        } else {
            None
        };
        let data = self.hook("deepFreeze", &[self.operation_data(input)?])?;
        self.charge(js.record_static(&[("id", id.clone()), ("kind", js.string(kind)), ("data", data.clone())])?)?;
        Ok(Operation {
            id: id_fact,
            kind: kind.into(),
            name: name.into(),
            span,
            started_monotonic: js.numeric(&monotonic).unwrap_or(f64::NAN),
            data: RefCell::new(self.owned.observes.get().then_some(data)),
            slot: self.owned.lifecycle.borrow_mut().record_operation(),
            error: RefCell::new(None),
        })
    }

    fn open_operation_span(&self, input: &J::Value, name: &str, [started, monotonic]: [J::Value; 2]) -> JsResult<J> {
        let js = self.js;
        let correlation = js.object()?;
        if !js.is_undefined(&js.get_static(input, "toolCallId")?) {
            js.set_static(&correlation, "toolCallId", &js.get_static(input, "toolCallId")?)?;
        }
        self.open_span(js.record_static(&[
            ("name", js.string(name)),
            ("runId", self.get("runId")?),
            ("parent", self.field("runSpan", "correlation")?),
            ("startedAt", started),
            ("monotonicMs", monotonic),
            ("correlation", correlation),
        ])?)
    }

    pub(super) fn end_operation(&self, id: J::Value, status: J::Value, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let input = self.default_operation_input(input)?;
        let mut operation = None;
        let mut clock = [js.undefined(), js.undefined()];
        let key = self.string_fact(&id)?;
        let facts = json!({"id": key, "status": self.string_fact(&status)?});
        self.run("ledgerEnd", facts, |step, payload| {
            match step {
                "status" => return from_host(js, self.display(&status)?),
                "operation" => {
                    operation = self.owned.operations.borrow().get(js, &id, &key);
                    return Ok(self.operation_facts(operation.as_deref()));
                }
                "clock" => {
                    clock = self.clock()?;
                    let [_, ended] = &clock;
                    let started = self.opened_operation(&operation)?.started_monotonic;
                    return Ok(json!(js.numeric(ended).unwrap_or(f64::NAN) - started));
                }
                "mark" => self.owned.lifecycle.borrow_mut().end_operation(
                    self.opened_operation(&operation)?.slot,
                    payload.as_str().unwrap_or_default(),
                ),
                "span" => {
                    let [ended, monotonic] = clock.clone();
                    self.end_operation_span(
                        self.opened_operation(&operation)?,
                        &input,
                        &[status.clone(), ended, monotonic],
                    )?;
                }
                _ => self.publish_operation(self.opened_operation(&operation)?, &input, &payload)?,
            }
            Ok(Value::Null)
        })?;
        Ok(js.undefined())
    }

    fn operation_facts(&self, operation: Option<&Operation<J>>) -> Value {
        operation.map_or(
            Value::Null,
            |entry| json!({ "kind": entry.kind, "ended": self.operation_status(entry).is_some() }),
        )
    }

    pub(super) fn operation_status(&self, operation: &Operation<J>) -> Option<&'static str> {
        self.owned.lifecycle.borrow().operation_status(operation.slot)
    }

    fn end_operation_span(
        &self,
        operation: &Operation<J>,
        input: &J::Value,
        [status, ended, monotonic]: &[J::Value; 3],
    ) -> JsResult<J, ()> {
        let js = self.js;
        if !js.is_undefined(&js.get_static(input, "error")?) {
            let error = self.hook("safeErrorRecord", &[js.get_static(input, "error")?])?;
            operation.error.replace(Some(error));
        }
        if let Some(span) = &operation.span {
            js.call_static(span, "end", &[status.clone(), ended.clone(), monotonic.clone()])?;
        }
        let error = operation.error.borrow().clone();
        if let Some(error) = error {
            self.call("errors", "push", &[error])?;
        }
        Ok(())
    }

    fn publish_operation(&self, operation: &Operation<J>, input: &J::Value, payload: &Value) -> JsResult<J, ()> {
        let js = self.js;
        let data = self.operation_data(input)?;
        js.copy_except(&data, &super::to_host(js, payload)?, &["name"])?;
        let error = operation.error.borrow().clone();
        if let Some(error) = error {
            js.set_static(&data, "error", &self.hook("errorData", &[error])?)?;
        }
        let data = self.hook("deepFreeze", &[data])?;
        self.charge(data.clone())?;
        self.emit_operation(operation, "end", data)
    }

    pub(super) fn emit_operation(&self, operation: &Operation<J>, phase: &str, data: J::Value) -> JsResult<J, ()> {
        let Some(span) = &operation.span else {
            return self.reserve_sequence();
        };
        self.emit(&operation.name, phase, [self.js.get_static(span, "correlation")?, data])
    }

    fn operation_data(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let data = js.object()?;
        js.spread(&data, js.get_static(input, "data")?)?;
        Ok(data)
    }

    fn default_operation_input(&self, input: J::Value) -> JsResult<J> {
        if self.js.is_undefined(&input) {
            self.js.object()
        } else {
            Ok(input)
        }
    }

    fn display(&self, value: &J::Value) -> JsResult<J> {
        self.js.global_call("String", std::slice::from_ref(value))
    }
}
