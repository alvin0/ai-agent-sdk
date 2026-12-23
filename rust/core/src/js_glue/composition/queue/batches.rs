use super::{Js, JsResult, Scheduler, callback_with, freeze};
use crate::{
    delivery::scheduler::{exporter_eligibility, retry_action, settlement},
    js_glue::promise::Scope,
};

pub(super) struct Policy;

impl Policy {
    pub(super) fn retry(retained: bool, more: bool) -> u8 {
        retry_action(usize::from(retained) | (usize::from(more) << 1))
    }

    fn exporter(paused: bool, best_effort: bool, down: bool, pressured: bool) -> u8 {
        exporter_eligibility(
            usize::from(paused)
                | (usize::from(best_effort) << 1)
                | (usize::from(down) << 2)
                | (usize::from(pressured) << 3),
        )
    }

    fn settle(status: &str, best_effort: bool, background: bool, tentative: bool) -> u8 {
        let status = match status {
            "complete" => 0,
            "partial" => 1,
            "failed" => 2,
            "timed-out" => 3,
            "aborted" => 4,
            "closed" => 5,
            "deferred" => 6,
            _ => 7,
        };
        settlement(
            status,
            usize::from(best_effort) | (usize::from(background) << 1) | (usize::from(tentative) << 2),
        )
    }
}

pub(super) struct Flush<J: Js> {
    pub(super) background: bool,
    pub(super) deadline: J::Value,
    pub(super) caller: J::Value,
    pub(super) failures: J::Value,
    pub(super) yield_before: J::Value,
}

impl<J: Js> Flush<J> {
    pub(super) fn new(js: J, [deadline, caller, yield_before]: [J::Value; 3], background: bool) -> JsResult<J, Self> {
        Ok(Self {
            background,
            deadline,
            caller,
            yield_before,
            failures: js.new_instance("Set", &[])?,
        })
    }

    fn contains(&self, js: J, index: &J::Value) -> JsResult<J, bool> {
        Ok(js.truthy(&js.call_static(&self.failures, "has", std::slice::from_ref(index))?))
    }
}

impl<J: Js> Scheduler<J> {
    pub(super) fn step_exporter(&self, index: J::Value) -> JsResult<J, bool> {
        let paused = self.pacing_flag("paused", &index)?;
        Ok(self.exporter_action(&index, paused)? & 1 != 0)
    }

    pub(super) fn pacing_flag(&self, method: &str, index: &J::Value) -> JsResult<J, bool> {
        Ok(self
            .js
            .truthy(&self.call("pacing", method, std::slice::from_ref(index))?))
    }

    fn exporter_action(&self, index: &J::Value, paused: bool) -> JsResult<J, u8> {
        let js = self.js;
        let best_effort = if paused {
            let position = js.invoke(
                &js.global_value("String")?,
                &js.undefined(),
                std::slice::from_ref(index),
            )?;
            let position = js.text(&position).unwrap_or_default();
            let exporter = js.get(&self.get("registrations")?, &position)?;
            js.text(&js.opt_get_static(&exporter, "requirement")?).as_deref() == Some("best-effort")
        } else {
            false
        };
        let down = best_effort && self.pacing_flag("down", index)?;
        Ok(Policy::exporter(paused, best_effort, down, down && self.pressured()?))
    }

    fn pressured(&self) -> JsResult<J, bool> {
        Ok(self
            .js
            .truthy(&self.call("store", "underPressure", &[self.field("hooks", "shedPressure")?])?))
    }

    pub(super) fn new_entries(&self, targets: &[J::Value]) -> JsResult<J, Vec<J::Value>> {
        let mut active = Vec::new();
        let js = self.js;
        for entry in targets {
            if js.truthy(&self.call("store", "contains", std::slice::from_ref(entry))?) {
                active.push(entry.clone());
            }
        }
        let mut entries = Vec::new();
        for entry in active {
            if !self.contains("assigned", &entry)? {
                entries.push(entry);
            }
        }
        Ok(entries)
    }

    pub(super) fn relevant(&self, targets: &[J::Value]) -> JsResult<J, Vec<J::Value>> {
        let js = self.js;
        let targets = js.new_instance("Set", &[js.array(targets)?])?;
        let mut relevant = Vec::new();
        for task in self.iterable(self.call("tasks", "values", &[])?)? {
            if self.task_contains(&task, &targets)? {
                relevant.push(task);
            }
        }
        Ok(relevant)
    }

    fn task_contains(&self, task: &J::Value, targets: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        for entry in js.elements(&js.get_static(task, "entries")?)? {
            if js.truthy(&js.call_static(targets, "has", &[entry])?) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn create_tasks(&self, entries: Vec<J::Value>) -> JsResult<J, ()> {
        if entries.is_empty() {
            return Ok(());
        }
        let js = self.js;
        let empty_bytes = self.field("store", "batchEnvelopeBytes")?;
        let store = self.get("store")?;
        let source = js.array(&entries)?;
        let mut cursor = 0.0;
        let length = self.js_number(&js.get_static(&source, "length")?);
        while cursor < length {
            let selected = self.hook(
                "selectBatch",
                &[source.clone(), js.number(cursor), empty_bytes.clone(), store.clone()],
            )?;
            cursor += self.js_number(&js.get_static(&selected, "length")?);
            self.create_task(selected)?;
        }
        Ok(())
    }

    fn create_task(&self, selected: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let entries = js.elements(&selected)?;
        let batch_input = self.batch_items(&entries)?;
        let limits = js.record_static(&[
            ("content", self.field("store", "content")?),
            ("maxItems", self.field("store", "maxBatchEvents")?),
            ("maxBytes", self.field("store", "maxBatchBytes")?),
        ])?;
        let batch = self.hook(
            "createDeliveryBatch",
            &[
                self.get("resource")?,
                batch_input,
                self.field("resources", "platform")?,
                limits,
            ],
        )?;
        let checkpoint = self.construct(
            "DeliveryCheckpoint",
            &[batch, self.get("registrations")?, self.get("resources")?],
        )?;
        let selected = freeze(js, selected)?;
        let task = freeze(
            js,
            js.record_static(&[("entries", selected.clone()), ("checkpoint", checkpoint)])?,
        )?;
        for entry in entries {
            self.call("assigned", "add", std::slice::from_ref(&entry))?;
            let keys = self.call("registrations", "keys", &[])?;
            self.call("pending", "set", &[entry, js.new_instance("Set", &[keys])?])?;
        }
        self.call("store", "protect", &[selected])?;
        self.call("tasks", "add", &[task])?;
        Ok(())
    }

    fn batch_items(&self, entries: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let mut events = Vec::new();
        let mut records = Vec::new();
        for entry in entries {
            match js.text(&js.get_static(entry, "kind")?).as_deref() {
                Some("event") => events.push(js.get_static(entry, "item")?),
                Some("run-record") => records.push(js.get_static(entry, "item")?),
                _ => {}
            }
        }
        js.record_static(&[("events", js.array(&events)?), ("records", js.array(&records)?)])
    }

    pub(super) async fn run_tasks(
        &self,
        tasks: Vec<J::Value>,
        mode: &Flush<J>,
        scope: &Scope<J>,
    ) -> JsResult<J, Vec<J::Value>> {
        let mut reports = Vec::new();
        let result = self.process_tasks(&tasks, (mode, scope), &mut reports).await;
        self.call("pacing", "failed", std::slice::from_ref(&mode.failures))?;
        if mode.background && reports.len() < tasks.len() {
            self.set("moreRetained", self.js.boolean(true))?;
        }
        result?;
        Ok(reports)
    }

    async fn process_tasks(
        &self,
        tasks: &[J::Value],
        (mode, scope): (&Flush<J>, &Scope<J>),
        reports: &mut Vec<J::Value>,
    ) -> JsResult<J, ()> {
        let js = self.js;
        let defer = self.defer(mode)?;
        for task in tasks {
            if self.should_yield(mode)? {
                break;
            }
            let checkpoint = js.get_static(task, "checkpoint")?;
            let report = js.call_static(
                &checkpoint,
                "run",
                &[mode.deadline.clone(), mode.caller.clone(), defer.clone()],
            )?;
            let report = scope.wait_result(Ok(report)).await?;
            reports.push(report.clone());
            self.apply(task, &report, mode)?;
        }
        Ok(())
    }

    fn should_yield(&self, mode: &Flush<J>) -> JsResult<J, bool> {
        let js = self.js;
        if !js.is_undefined(&mode.yield_before) {
            let value = js.invoke(&mode.yield_before, &js.undefined(), &[])?;
            if js.equal(&value, &js.boolean(true)) {
                return Ok(true);
            }
        }
        Ok(mode.background && self.js_number(&self.platform("monotonicNow")?) >= self.js_number(&mode.deadline))
    }

    fn defer(&self, mode: &Flush<J>) -> JsResult<J> {
        let js = self.js;
        if !mode.background {
            return Ok(js.undefined());
        }
        let data = js.array(&[self.state.clone(), mode.failures.clone(), mode.deadline.clone()])?;
        callback_with(js, &data, |js, data, args| {
            let queue = Self {
                js,
                state: js.get_static(&data, "0")?,
            };
            let index = queue.arg(args, 0);
            let counter = js.call_static(&js.get_static(&data, "1")?, "has", std::slice::from_ref(&index))?;
            let defer = queue.pacing_flag("paused", &index)?
                || js.truthy(&counter)
                || queue.js_number(&queue.platform("monotonicNow")?) >= queue.js_number(&js.get_static(&data, "2")?);
            Ok(js.boolean(defer))
        })
    }

    fn apply(&self, task: &J::Value, report: &J::Value, mode: &Flush<J>) -> JsResult<J, ()> {
        let js = self.js;
        let entries = js.get_static(task, "entries")?;
        for row in js.elements(&js.get_static(report, "exporters")?)? {
            self.apply_row(&entries, &row, mode)?;
        }
        let settled = self.settled(&entries)?;
        if js.truthy(&js.get_static(report, "complete")?) {
            self.delivered(&settled)?;
        }
        self.call("store", "remove", &[js.array(&settled)?])?;
        if js.equal(&self.index(settled.len()), &js.get_static(&entries, "length")?) {
            self.call("tasks", "delete", std::slice::from_ref(task))?;
        }
        Ok(())
    }

    fn apply_row(&self, entries: &J::Value, row: &J::Value, mode: &Flush<J>) -> JsResult<J, ()> {
        let js = self.js;
        let terminal = self.settle_failure(row, mode)?;
        let delivery = js.get_static(row, "delivery")?;
        let index = js.get_static(row, "exporterIndex")?;
        for entry in super::acks::acknowledged(js, entries, &delivery, terminal)? {
            self.ack(entry, index.clone(), terminal)?;
        }
        Ok(())
    }

    fn ack(&self, entry: J::Value, index: J::Value, terminal: bool) -> JsResult<J, ()> {
        let js = self.js;
        if terminal {
            self.call("failed", "add", std::slice::from_ref(&entry))?;
        }
        js.opt_call(&self.call("pending", "get", &[entry])?, "delete", &[index])?;
        Ok(())
    }

    fn settled(&self, entries: &J::Value) -> JsResult<J, Vec<J::Value>> {
        let js = self.js;
        let mut settled = Vec::new();
        for entry in js.elements(entries)? {
            let pending = self.call("pending", "get", std::slice::from_ref(&entry))?;
            if self.js_number(&js.opt_get_static(&pending, "size")?) == 0.0 {
                settled.push(entry);
            }
        }
        for entry in &settled {
            self.call("finished", "add", std::slice::from_ref(entry))?;
        }
        Ok(settled)
    }

    fn delivered(&self, entries: &[J::Value]) -> JsResult<J, ()> {
        let js = self.js;
        for entry in entries {
            self.call("delivered", "add", std::slice::from_ref(entry))?;
        }
        if self.js_number(&self.field("registrations", "length")?) > 0.0 && !entries.is_empty() {
            self.counter("exported", self.index(entries.len()))?;
            let now = js.new_instance("Date", &[self.platform("wallNow")?])?;
            self.set("lastExportAt", js.call_static(&now, "toISOString", &[])?)?;
        }
        Ok(())
    }

    fn settle_failure(&self, row: &J::Value, mode: &Flush<J>) -> JsResult<J, bool> {
        let js = self.js;
        let status = js
            .text(&js.get_static(&js.get_static(row, "delivery")?, "status")?)
            .unwrap_or_default();
        let requirement = js.text(&js.get_static(row, "requirement")?).unwrap_or_default();
        let index = js.get_static(row, "exporterIndex")?;
        let tentative = mode.background && self.pacing_flag("tentative", &index)?;
        let action = Policy::settle(&status, requirement == "best-effort", mode.background, tentative);
        if action & 1 != 0 {
            self.call("pacing", "delivered", std::slice::from_ref(&index))?;
        }
        if action & 32 != 0 {
            let deferred = self.pacing_flag("paused", &index)? || mode.contains(js, &index)?;
            return Ok(deferred && self.exporter_action(&index, true)? & 2 != 0);
        }
        if action & 2 != 0 {
            js.call_static(&mode.failures, "add", &[index])?;
        }
        if action & 4 != 0 {
            self.counter("exporterFailures", js.number(1.0))?;
            if requirement == "required" {
                self.set("requiredFailure", js.boolean(true))?;
            }
        }
        Ok(action & 8 != 0 || (action & 16 != 0 && self.pressured()?))
    }
}
