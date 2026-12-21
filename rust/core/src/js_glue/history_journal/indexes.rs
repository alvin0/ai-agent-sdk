use super::{INITIAL_RANGE, Journals};
use crate::js_glue::{Js, JsResult};

impl<J: Js> Journals<J> {
    pub(super) fn query(&self, history: &J::Value, cutoff: Option<J::Value>) -> JsResult<J> {
        let js = self.js;
        let cutoff = match cutoff {
            Some(value) => match index(js, &value) {
                Some(value) => Some(value),
                None => return Ok(js.undefined()),
            },
            None => None,
        };
        let journal = self.journal(history)?;
        if js.is_undefined(&journal) {
            return Ok(js.undefined());
        }
        let result = match cutoff {
            Some(value) => self.task(&journal, value),
            None => self.unanswered(&journal),
        };
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                js.caught(error)?;
                self.disable(&journal)
            }
        }
    }

    fn task(&self, journal: &J::Value, cutoff: u32) -> JsResult<J> {
        let js = self.js;
        if cutoff >= self.end(journal)? {
            return Ok(js.boolean(false));
        }
        let previous = js.get_static(journal, "taskWindow")?;
        if js.equal(&previous, &js.boolean(false)) || !self.native_clone()? {
            return Ok(js.undefined());
        }
        let Some(window) = self.window(previous, cutoff, false)? else {
            return self.disable(journal);
        };
        js.set(journal, "taskWindow", &window)?;
        let end = self.end(journal)?;
        let previous_start = self.position(&window, "start")?;
        let start = if cutoff < previous_start {
            cutoff
        } else {
            self.position(&window, "end")?
        };
        let index = js.get_static(&window, "index")?;
        if start == end {
            return js.call_static(&index, "taskChangedSince", &[js.number(f64::from(cutoff))]);
        }
        let Some(sources) = self.capture(journal, start, end)? else {
            return self.disable(journal);
        };
        let changed = js.call_static(
            &index,
            "recordUserInputRange",
            &[
                js.number(f64::from(start)),
                js.string(&sources),
                js.number(f64::from(cutoff)),
            ],
        )?;
        self.update(&window, start.min(previous_start), end)?;
        Ok(changed)
    }

    fn unanswered(&self, journal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let previous = js.get_static(journal, "taskWindow")?;
        if js.truthy(&js.get_static(journal, "terminalDisabled")?)
            || js.equal(&previous, &js.boolean(false))
            || !self.native_clone()?
        {
            return Ok(js.undefined());
        }
        if js.is_undefined(&previous) && self.end(journal)? < INITIAL_RANGE * 2 {
            return Ok(js.undefined());
        }
        let end = self.end(journal)?;
        let Some(window) = self.window(previous, end, true)? else {
            return self.disable_terminal(journal);
        };
        let index = js.get_static(&window, "index")?;
        if !self.has_terminal(&index)? {
            return self.disable_terminal(journal);
        }
        js.set(journal, "taskWindow", &window)?;
        let mut result = self.terminal_tail(journal, &window, end)?;
        let mut count = INITIAL_RANGE;
        while result == Some(0) {
            let start = self.position(&window, "start")?;
            if start == 0 {
                break;
            }
            result = self.terminal_range(journal, &window, start.saturating_sub(count)..start)?;
            count = count.saturating_mul(4);
        }
        Ok(result
            .filter(|code| *code != 0)
            .map_or_else(|| js.undefined(), |code| js.boolean(code == 2)))
    }

    fn terminal_tail(&self, journal: &J::Value, window: &J::Value, end: u32) -> JsResult<J, Option<u32>> {
        let js = self.js;
        let previous_end = self.position(window, "end")?;
        if previous_end < end {
            return self.terminal_range(journal, window, previous_end..end);
        }
        let start = self.position(window, "start")?;
        if start == end {
            return Ok(Some(0));
        }
        let value = js.call_static(
            &js.get_static(window, "index")?,
            "terminalInputState",
            &[js.boolean(start == 0)],
        )?;
        Ok(index(js, &value))
    }

    fn terminal_range(
        &self,
        journal: &J::Value,
        window: &J::Value,
        range: std::ops::Range<u32>,
    ) -> JsResult<J, Option<u32>> {
        let std::ops::Range { start, end } = range;
        let js = self.js;
        let Some(sources) = self.capture(journal, start, end)? else {
            self.disable(journal)?;
            return Ok(None);
        };
        if js.truthy(&js.get_static(journal, "terminalDisabled")?) {
            return Ok(None);
        }
        let earliest = start.min(self.position(window, "start")?);
        let result = js.call_static(
            &js.get_static(window, "index")?,
            "recordTerminalInputRange",
            &[
                js.number(f64::from(start)),
                js.string(&sources),
                js.boolean(earliest == 0),
            ],
        )?;
        self.update(window, earliest, end.max(self.position(window, "end")?))?;
        Ok(index(js, &result))
    }

    fn window(&self, previous: J::Value, position: u32, terminal: bool) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        if js.truthy(&previous) {
            return Ok(Some(previous));
        }
        let runtime = self.hook("getPersistentRustRuntime", &[])?;
        let constructor = js.opt_get_static(&runtime, "HistoryIndex")?;
        let prototype = js.opt_get_static(&constructor, "prototype")?;
        if js.is_undefined(&js.opt_get_static(&prototype, "recordUserInputRange")?)
            || js.is_undefined(&js.get_static(&prototype, "taskChangedSince")?)
            || (terminal && !self.has_terminal(&prototype)?)
        {
            return Ok(None);
        }
        let index = js.construct(&constructor, &[])?;
        let position = js.number(f64::from(position));
        js.record(&[("index", index), ("start", position.clone()), ("end", position)])
            .map(Some)
    }

    fn has_terminal(&self, index: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        Ok(!js.is_undefined(&js.get_static(index, "recordTerminalInputRange")?)
            && !js.is_undefined(&js.get_static(index, "terminalInputState")?))
    }

    fn position(&self, window: &J::Value, key: &'static str) -> JsResult<J, u32> {
        let value = self.js.get_static(window, key)?;
        index(self.js, &value).ok_or_else(|| self.js.error("TypeError", "Invalid history index position"))
    }

    fn end(&self, journal: &J::Value) -> JsResult<J, u32> {
        self.position(&self.js.get_static(journal, "log")?, "length")
    }

    fn update(&self, window: &J::Value, start: u32, end: u32) -> JsResult<J, ()> {
        let js = self.js;
        js.set(window, "start", &js.number(f64::from(start)))?;
        js.set(window, "end", &js.number(f64::from(end)))
    }

    pub(super) fn disable(&self, journal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let window = js.get_static(journal, "taskWindow")?;
        js.set(journal, "taskWindow", &js.boolean(false))?;
        if js.truthy(&window) {
            js.opt_call(&js.get_static(&window, "index")?, "free", &[])?;
        }
        Ok(js.undefined())
    }

    fn disable_terminal(&self, journal: &J::Value) -> JsResult<J> {
        self.js.set(journal, "terminalDisabled", &self.js.boolean(true))?;
        Ok(self.js.undefined())
    }

    fn capture(&self, journal: &J::Value, start: u32, end: u32) -> JsResult<J, Option<String>> {
        let js = self.js;
        let log = js.get_static(journal, "log")?;
        let mut sources = String::new();
        for position in start..end {
            let entry = js.get(&log, &position.to_string())?;
            let Some(code) = self.source(&entry)? else {
                return Ok(None);
            };
            if matches!(code, 1 | 4) && !self.valid_sequence(&entry, position)? {
                self.disable_terminal(journal)?;
            }
            sources.push(char::from(code));
        }
        Ok(Some(sources))
    }

    fn valid_sequence(&self, entry: &J::Value, position: u32) -> JsResult<J, bool> {
        Ok(self.own(entry, "seq")?
            && self.js.numeric(&self.js.get_static(entry, "seq")?) == Some(f64::from(position) + 1.0))
    }

    fn own(&self, value: &J::Value, key: &'static str) -> JsResult<J, bool> {
        Ok(self
            .js
            .truthy(&self.hook("hasOwn", &[value.clone(), self.js.string(key)])?))
    }

    fn source(&self, entry: &J::Value) -> JsResult<J, Option<u8>> {
        let js = self.js;
        if !self.own(entry, "event")? || !self.own(&js.get_static(entry, "event")?, "kind")? {
            return Ok(None);
        }
        let event = js.get_static(entry, "event")?;
        let kind = js.get_static(&event, "kind")?;
        if js.equal(&kind, &js.string("assistant")) {
            return Ok(Some(4));
        }
        if !js.equal(&js.get_static(&event, "kind")?, &js.string("user")) {
            return Ok(Some(0));
        }
        let message = || js.get_static(&event, "message");
        let source = || js.get_static(&message()?, "source");
        if !self.own(&event, "message")? || !self.own(&message()?, "source")? || !self.own(&source()?, "kind")? {
            return Ok(None);
        }
        Ok(Some(match js.text(&js.get_static(&source()?, "kind")?).as_deref() {
            Some("user") => 1,
            Some("agent-message") => 2,
            Some("a2a-message") => 3,
            _ => 0,
        }))
    }
}

fn index<J: Js>(js: J, value: &J::Value) -> Option<u32> {
    let number = js
        .numeric(value)
        .filter(|number| (0.0..=f64::from(u32::MAX)).contains(number) && number.fract() == 0.0)?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Validated u32 index"
    )]
    Some(number as u32)
}
