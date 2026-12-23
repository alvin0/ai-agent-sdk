use super::{Js, JsResult, Scheduler, batches::Flush, freeze};
use crate::composition::{boundary_rank, open_status};

impl<J: Js> Scheduler<J> {
    pub(super) fn flush_state(&self, mode: &Flush<J>, reports: &[J::Value]) -> JsResult<J, Option<&'static str>> {
        let js = self.js;
        if self.flag("sealed")? || js.truthy(&self.field("resources", "isClosed")?) {
            return Ok(Some("closed"));
        }
        if js.truthy(&js.opt_get_static(&mode.caller, "aborted")?) {
            return Ok(Some("aborted"));
        }
        let deadline = self.js_number(&mode.deadline);
        if deadline.is_finite()
            && self.js_number(&self.platform("monotonicNow")?) < deadline
            && !self.any_row(reports, |status| status == "timed-out")?
        {
            return Ok(None);
        }
        if !mode.background {
            self.counter("flushTimeouts", js.number(1.0))?;
        }
        Ok(Some("timed-out"))
    }

    pub(super) fn step_outcome(&self, report: &J::Value, mode: &Flush<J>) -> JsResult<J> {
        let js = self.js;
        let reports = js.elements(&js.get_static(report, "batches")?)?;
        let status = js.text(&js.get_static(report, "status")?).unwrap_or_default();
        let paced = self.js_number(&js.get_static(&mode.failures, "size")?) > 0.0;
        let complete = !matches!(status.as_str(), "timed-out" | "closed") && !paced && self.step_complete(&reports)?;
        let progressed = self.any_row(&reports, |status| matches!(status, "complete" | "partial"))?;
        js.record_static(&[
            ("complete", js.boolean(complete)),
            ("paced", js.boolean(paced)),
            ("progressed", js.boolean(progressed)),
        ])
    }

    fn any_row(&self, reports: &[J::Value], test: impl Fn(&str) -> bool) -> JsResult<J, bool> {
        self.match_rows(reports, |row| {
            let js = self.js;
            let status = js.get_static(&js.get_static(row, "delivery")?, "status")?;
            Ok(js.text(&status).is_some_and(|status| test(&status)))
        })
    }

    fn step_complete(&self, reports: &[J::Value]) -> JsResult<J, bool> {
        Ok(!self.match_rows(reports, |row| Ok(!self.step_row_complete(row)?))?)
    }

    fn match_rows(&self, reports: &[J::Value], test: impl Fn(&J::Value) -> JsResult<J, bool>) -> JsResult<J, bool> {
        for report in reports {
            if self.match_batch(report, &test)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn match_batch(&self, report: &J::Value, test: impl Fn(&J::Value) -> JsResult<J, bool>) -> JsResult<J, bool> {
        let js = self.js;
        for row in js.elements(&js.get_static(report, "exporters")?)? {
            if test(&row)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn step_row_complete(&self, row: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let delivery = js.get_static(row, "delivery")?;
        Ok(js.truthy(&js.get_static(&delivery, "complete")?)
            || js.text(&js.get_static(&delivery, "status")?).as_deref() == Some("deferred"))
    }

    pub(super) fn report(&self, forced: Option<&str>, targets: &[J::Value], reports: Vec<J::Value>) -> JsResult<J> {
        let js = self.js;
        let required = self.required_indices()?;
        let [pending_items, pending_required] = self.pending_counts(targets, &required)?;
        let required_complete = forced.is_none() && pending_required == 0;
        let complete = required_complete && pending_items == 0 && self.all_complete(&reports, targets)?;
        let boundary = if required_complete && !required.is_empty() {
            self.required_boundary(required)?
        } else {
            js.string("none")
        };
        let status = js.string(forced.unwrap_or_else(|| open_status(complete, required_complete)));
        freeze(
            js,
            js.record_static(&[
                ("status", status),
                ("requiredComplete", js.boolean(required_complete)),
                ("complete", js.boolean(complete)),
                ("reachedBoundary", boundary),
                ("targetItems", self.index(targets.len())),
                ("pendingRequired", self.index(pending_required)),
                ("pendingItems", self.index(pending_items)),
                ("batches", freeze(js, js.array(&reports)?)?),
            ])?,
        )
    }

    fn required_indices(&self) -> JsResult<J, Vec<usize>> {
        let js = self.js;
        let mut indices = Vec::new();
        for (index, exporter) in self.registrations()?.iter().enumerate() {
            if js.text(&js.get_static(exporter, "requirement")?).as_deref() == Some("required") {
                indices.push(index);
            }
        }
        Ok(indices)
    }

    fn pending_counts(&self, targets: &[J::Value], required: &[usize]) -> JsResult<J, [usize; 2]> {
        let js = self.js;
        let mut items = 0;
        let mut pending_required = 0;
        for entry in targets {
            if self.contains("finished", entry)? {
                continue;
            }
            let pending = self.call("pending", "get", std::slice::from_ref(entry))?;
            if js.is_undefined(&pending) {
                items += 1;
                pending_required += usize::from(!required.is_empty());
                continue;
            }
            items += usize::from(self.js_number(&js.get_static(&pending, "size")?) > 0.0);
            pending_required += usize::from(self.any_required(&pending, required)?);
        }
        Ok([items, pending_required])
    }

    fn any_required(&self, pending: &J::Value, required: &[usize]) -> JsResult<J, bool> {
        let js = self.js;
        for index in required {
            if js.truthy(&js.call_static(pending, "has", &[self.index(*index)])?) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn all_complete(&self, reports: &[J::Value], targets: &[J::Value]) -> JsResult<J, bool> {
        let js = self.js;
        for report in reports {
            if !js.truthy(&js.get_static(report, "complete")?) {
                return Ok(false);
            }
        }
        for entry in targets {
            if self.contains("failed", entry)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn required_boundary(&self, required: Vec<usize>) -> JsResult<J> {
        let js = self.js;
        let registrations = self.get("registrations")?;
        let rank = |value: &J::Value| boundary_rank(js.text(value).as_deref());
        let mut boundary = None;
        for index in required {
            let next = js.get_static(&js.get(&registrations, &index.to_string())?, "boundary")?;
            boundary = Some(match boundary {
                Some(prior) if rank(&prior) <= rank(&next) => prior,
                _ => next,
            });
        }
        Ok(boundary.unwrap_or_else(|| js.string("none")))
    }
}
