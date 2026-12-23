use super::batches::{Flush, Policy};
use super::{Js, JsResult, Scheduler, callback_with};
use crate::js_glue::promise::{Scope, promise};

impl<J: Js> Scheduler<J> {
    pub(super) fn initialize_drain(&self) -> JsResult<J, ()> {
        let js = self.js;
        let now = self.callback(move |queue, _| queue.platform("monotonicNow"))?;
        self.set("pacing", self.construct("ExporterPacing", std::slice::from_ref(&now))?)?;
        let host = js.record_static(&[
            (
                "canDrain",
                self.callback(move |queue, _| Ok(js.boolean(queue.can_drain()?)))?,
            ),
            (
                "hasBacklog",
                self.callback(move |queue, args| Ok(js.boolean(queue.has_backlog(js.truthy(&queue.arg(args, 0)))?)))?,
            ),
            ("stepTargets", self.callback(move |queue, _| queue.step_targets())?),
            ("resumeAt", self.callback(move |queue, _| queue.resume_at())?),
            (
                "flush",
                self.callback(move |queue, args| queue.background(queue.arg(args, 0), queue.arg(args, 1)))?,
            ),
            (
                "foregroundWaiting",
                self.callback(move |queue, _| Ok(js.boolean(queue.waiting()? > 0.0)))?,
            ),
            (
                "enqueue",
                self.callback(move |queue, args| {
                    queue.enqueue(queue.arg(args, 0))?;
                    Ok(js.undefined())
                })?,
            ),
        ])?;
        self.set("drain", self.construct("BackgroundDrain", &[host, now])?)
    }

    fn can_drain(&self) -> JsResult<J, bool> {
        let js = self.js;
        Ok(!self.flag("sealed")?
            && !js.truthy(&self.field("store", "isClosed")?)
            && !js.truthy(&self.field("resources", "isClosed")?)
            && self.js_number(&self.field("registrations", "length")?) > 0.0)
    }

    fn has_backlog(&self, force: bool) -> JsResult<J, bool> {
        for (index, _) in self.registrations()?.iter().enumerate() {
            if !self.step_exporter(self.index(index))? {
                continue;
            }
            let js = self.js;
            let backlog = if force {
                !js.truthy(&self.call("store", "hasNoBacklog", &[])?)
            } else {
                js.truthy(&self.call("store", "hasBatchBacklog", &[])?)
            };
            return Ok(backlog || self.retry_due()?);
        }
        Ok(false)
    }

    fn resume_at(&self) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&self.call("store", "hasNoBacklog", &[])?) && self.size("tasks")? == 0.0 {
            return Ok(js.undefined());
        }
        let keys = self.call("registrations", "keys", &[])?;
        let all = js.function(move |_| Ok(js.boolean(true)))?;
        self.call("pacing", "earliestResume", &[keys, all])
    }

    fn waiting(&self) -> JsResult<J, f64> {
        Ok(self.js_number(&self.get("foregroundWaiting")?))
    }

    fn queue_foreground(&self, change: f64) -> JsResult<J, ()> {
        self.set("foregroundWaiting", self.js.number(self.waiting()? + change))
    }

    fn enqueue(&self, work: J::Value) -> JsResult<J> {
        let js = self.js;
        let run = self.call("tail", "then", &[work])?;
        let noop = js.function(move |_| Ok(js.undefined()))?;
        self.set("tail", js.call_static(&run, "then", &[noop.clone(), noop])?)?;
        Ok(run)
    }

    pub(super) fn schedule(&self, targets: J::Value, deadline: J::Value, caller: J::Value) -> JsResult<J> {
        let js = self.js;
        self.queue_foreground(1.0)?;
        let data = js.array(&[self.state.clone(), targets, deadline, caller])?;
        let work = callback_with(js, &data, |js, data, _| {
            let queue = Self {
                js,
                state: js.get_static(&data, "0")?,
            };
            queue.queue_foreground(-1.0)?;
            let targets = js.get_static(&data, "1")?;
            let mode = Flush::new(
                js,
                [js.get_static(&data, "2")?, js.get_static(&data, "3")?, js.undefined()],
                false,
            )?;
            promise(
                js,
                |scope| async move { queue.flush_once(targets, &mode, &scope).await },
            )
        })?;
        self.enqueue(work)
    }

    fn background(&self, targets: J::Value, yield_to_caller: J::Value) -> JsResult<J> {
        let js = self.js;
        let queue = Self {
            js,
            state: self.state.clone(),
        };
        promise(js, |scope| async move {
            let deadline = queue.js_number(&queue.platform("monotonicNow")?) + queue.js_number(&queue.get("timeout")?);
            let mode = Flush::new(js, [js.number(deadline), js.undefined(), yield_to_caller], true)?;
            let report = queue.flush_once(targets, &mode, &scope).await?;
            scope.checkpoint().await?;
            queue.step_outcome(&report, &mode)
        })
    }

    async fn flush_once(&self, targets: J::Value, mode: &Flush<J>, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let targets = js.elements(&targets)?;
        if let Some(before) = self.flush_state(mode, &[])? {
            return self.report(Some(before), &targets, vec![]);
        }
        self.create_tasks(self.new_entries(&targets)?)?;
        let relevant = self.relevant(&targets)?;
        let reports = self.run_tasks(relevant, mode, scope).await?;
        scope.checkpoint().await?;
        self.report(self.flush_state(mode, &reports)?, &targets, reports)
    }

    fn retry_due(&self) -> JsResult<J, bool> {
        match Policy::retry(self.size("tasks")? > 0.0, self.flag("moreRetained")?) {
            1 => return Ok(true),
            2 => {}
            _ => return Ok(false),
        }
        for (index, _) in self.registrations()?.iter().enumerate() {
            let index = self.index(index);
            if self.pacing_flag("failing", &index)? && self.step_exporter(index)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn step_targets(&self) -> JsResult<J> {
        let js = self.js;
        let limit = self.js_number(&self.field("store", "maxBatchEvents")?)
            * self.js_number(&self.field("hooks", "batchesPerStep")?);
        let retained = self.retained()?;
        let mut targets = Vec::new();
        let mut included = 0;
        for task in &retained {
            if self.js_number(&self.index(targets.len())) >= limit {
                break;
            }
            targets.extend(js.elements(&js.get_static(task, "entries")?)?);
            included += 1;
        }
        self.set("moreRetained", js.boolean(included < retained.len()))?;
        targets.extend(js.elements(&self.call("store", "unprotectedEntries", &[js.number(limit)])?)?);
        if targets.is_empty() {
            Ok(js.undefined())
        } else {
            js.array(&targets)
        }
    }

    fn retained(&self) -> JsResult<J, Vec<J::Value>> {
        let mut retained = Vec::new();
        for task in self.iterable(self.call("tasks", "values", &[])?)? {
            if self.task_has_eligible(&task)? {
                retained.push(task);
            }
        }
        Ok(retained)
    }

    fn task_has_eligible(&self, task: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        for entry in js.elements(&js.get_static(task, "entries")?)? {
            let pending = self.call("pending", "get", &[entry])?;
            if js.nullish(&pending) {
                continue;
            }
            if self.pending_has_eligible(pending)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn pending_has_eligible(&self, pending: J::Value) -> JsResult<J, bool> {
        for index in self.iterable(pending)? {
            if self.step_exporter(index)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
