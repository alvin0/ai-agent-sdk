use super::{Js, JsResult, Live};
impl<J: Js> Live<J> {
    pub(super) fn progress_actions(&self) -> JsResult<J> {
        let actions = self.callbacks(
            "progressActions",
            &[
                ("perform", |s, a| s.perform_progress(s.arg(a, 0))),
                ("parse", |s, a| s.configure_progress("parse", s.arg(a, 0))),
                ("execute", |s, a| s.configure_progress("configure", s.arg(a, 0))),
                ("view", |s, _| s.host("readProgress", &[s.get("engine")?])),
                ("stop", |s, a| s.resume_progress("stop", &[("reason", s.arg(a, 0))])),
            ],
        )?;
        self.team.describe(actions, "parse:1,execute:1")
    }
    fn configure_progress(&self, kind: &str, args: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let result = self.host(
            "configureProgress",
            &[self.get("engine")?, js.string(kind), args.clone()],
        )?;
        self.perform_progress(js.get_static(&result, "actions")?)?;
        let error = js.get_static(&result, "error")?;
        if !js.equal(&error, &js.null()) {
            return Err(js.throw(self.host("teamError", &[error])?));
        }
        if kind == "parse" {
            Ok(args)
        } else {
            js.get_static(&result, "value")
        }
    }
    fn resume_progress(&self, kind: &str, fields: &[(&'static str, J::Value)]) -> JsResult<J> {
        let js = self.team.js;
        let mut command = vec![("kind", js.string(kind))];
        command.extend_from_slice(fields);
        self.perform_progress(self.host("publishProgress", &[self.get("engine")?, js.record_static(&command)?])?)
    }
    fn inform_progress(&self, event: J::Value, ticket: J::Value) -> JsResult<J> {
        let threw = self.host("notifyProgress", &[event, self.get("observers")?])?;
        self.resume_progress("observed", &[("ticket", ticket), ("threw", threw)])
    }
    fn perform_progress(&self, actions: J::Value) -> JsResult<J> {
        let js = self.team.js;
        if js.nullish(&actions) {
            return self.empty();
        }
        for action in js.elements(&actions)? {
            self.progress_step(action)?;
        }
        self.empty()
    }
    fn progress_step(&self, action: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let field = |k| js.get_static(&action, k);
        match js.text(&field("kind")?).as_deref() {
            Some("arm") => {
                let old = self.get("progressTimer")?;
                if !js.is_undefined(&old) {
                    self.host("clearProgress", &[js.get_static(&old, "timer")?])?;
                }
                let [schedule, ticket, delay] = js.read_slots(&action, ["schedule", "ticket", "delayMs"])?;
                let fire = self.bind(&[ticket], Self::timer_fired)?;

                let timer = self.host("armProgress", &[delay, fire])?;
                self.put(
                    "progressTimer",
                    js.record_static(&[("schedule", schedule), ("timer", timer)])?,
                )?;
            }
            Some("disarm") => {
                let old = self.get("progressTimer")?;
                if js.equal(&js.opt_get_static(&old, "schedule")?, &field("schedule")?) {
                    self.host("clearProgress", &[js.get_static(&old, "timer")?])?;
                    self.put("progressTimer", js.undefined())?;
                }
                if !js.is_undefined(&field("event")?) {
                    self.inform_progress(field("event")?, js.undefined())?;
                }
            }
            Some("deliver") => {
                self.inform_progress(field("event")?, field("ticket")?)?;
            }
            _ => {}
        }
        self.empty()
    }
    fn timer_fired(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        if js.equal(
            &js.opt_get_static(&self.get("progressTimer")?, "timer")?,
            &self.arg(a, 1),
        ) {
            self.put("progressTimer", js.undefined())?;
        }
        self.resume_progress("timer", &[("ticket", self.arg(a, 0))])
    }
}
