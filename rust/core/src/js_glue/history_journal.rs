mod indexes;

use super::{Js, JsResult, Type, assistant_ids};

const INITIAL_RANGE: u32 = 16;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let method = js.get_static(args, "0")?;
    let journal = Journals {
        js,
        hooks: js.get_static(args, "1")?,
    };
    let value = js.get_static(args, "2")?;
    let next = || js.get_static(args, "3");
    match js.text(&method).as_deref() {
        Some("track") => journal.track(value, next()?),
        Some("rawSnapshots") => Ok(js.boolean(journal.raw_snapshots()?)),
        Some("freeze") => journal.freeze(value),
        Some("clone") => journal.clone(value),
        Some("exclude") => journal.exclude(&value, next()?),
        Some("invalidate") => journal.invalidate(&value),
        Some("task") => journal.query(&value, Some(next()?)),
        Some("unanswered") => journal.query(&value, None),
        _ => Err(js.error("TypeError", "Unknown history journal operation")),
    }
}

pub(super) struct Journals<J: Js> {
    pub(super) js: J,
    pub(super) hooks: J::Value,
}

impl<J: Js> Journals<J> {
    pub(super) fn new(js: J, hooks: J::Value) -> Self {
        Self { js, hooks }
    }

    pub(super) fn append_to_log(&self, history: &J::Value, log: &J::Value, entries: Vec<J::Value>) -> JsResult<J, ()> {
        let js = self.js;
        let hooks = self.constant("assistantIdHooks")?;
        let map = js.get_static(&hooks, "journals")?;
        let runtime = js.get_static(&hooks, "requireAgentRuntime")?;
        for entry in entries {
            let position = js.call_static(log, "push", std::slice::from_ref(&entry))?;
            self.exclude(history, entry.clone())?;
            let event = js.get_static(&entry, "event")?;
            if js.equal(&js.get_static(&event, "kind")?, &js.string("assistant")) {
                assistant_ids::append(js, [map.clone(), history.clone(), entry, position], runtime.clone())?;
            }
        }
        Ok(())
    }

    fn constant(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.hooks, key)
    }

    fn hook(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.invoke(&self.constant(key)?, &self.js.undefined(), args)
    }

    fn track(&self, history: J::Value, log: J::Value) -> JsResult<J> {
        let js = self.js;
        self.hook("trackAssistantIds", std::slice::from_ref(&history))?;
        js.call_static(
            &self.constant("journals")?,
            "set",
            &[history, js.record_static(&[("log", log)])?],
        )?;
        Ok(js.undefined())
    }

    fn journal(&self, history: &J::Value) -> JsResult<J> {
        self.js
            .call_static(&self.constant("journals")?, "get", std::slice::from_ref(history))
    }

    pub(super) fn native_clone(&self) -> JsResult<J, bool> {
        let js = self.js;
        Ok(js.equal(
            &js.global_value("structuredClone")?,
            &self.constant("cloneForIndexing")?,
        ))
    }

    pub(super) fn intrinsic_freeze(&self) -> JsResult<J, bool> {
        let js = self.js;
        let freeze = js.get_static(&js.global_value("Object")?, "freeze")?;
        Ok(js.equal(&freeze, &self.constant("freezeEntries")?))
    }

    fn raw_snapshots(&self) -> JsResult<J, bool> {
        let js = self.js;
        let array = js.get_static(&js.global_value("Array")?, "prototype")?;
        let symbol = js.get_static(&js.global_value("Symbol")?, "iterator")?;
        let iterator = js.call_static(&js.global_value("Reflect")?, "get", &[array, symbol])?;
        Ok(js.equal(&iterator, &self.constant("historyIterator")?) && self.intrinsic_freeze()?)
    }

    pub(super) fn freeze(&self, value: J::Value) -> JsResult<J> {
        if !self.native_clone()? || !self.intrinsic_freeze()? {
            return self.hook("deepFreeze", &[value]);
        }
        self.hook("freezeClonedGraph", &[value])
    }

    pub(super) fn freeze_rows(&self, rows: J::Value, fallback: J::Value) -> JsResult<J> {
        let js = self.js;
        let map = js.get_static(&rows, "map")?;
        let object = js.global_value("Object")?;
        if js.equal(&map, &self.constant("historyMap")?)
            && self.raw_rows(&rows)?
            && js.equal(&js.get_static(&object, "keys")?, &self.constant("objectKeys")?)
            && js.equal(&js.get_static(&object, "isFrozen")?, &self.constant("objectIsFrozen")?)
        {
            return self.hook("freezeClonedGraph", &[rows]);
        }
        js.invoke(&map, &rows, &[fallback])
    }

    pub(super) fn raw_rows(&self, rows: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        Ok(self.native_clone()?
            && self.raw_snapshots()?
            && !js.truthy(&js.call_static(&self.constant("hostClones")?, "has", std::slice::from_ref(rows))?))
    }

    pub(super) fn append_method(&self, log: &J::Value) -> JsResult<J, Option<J::Value>> {
        let push = self.js.get_static(log, "push")?;
        Ok(self.js.equal(&push, &self.constant("historyPush")?).then_some(push))
    }

    pub(super) fn clone(&self, value: J::Value) -> JsResult<J> {
        self.clone_with(value, self.js.global_value("structuredClone")?)
    }

    pub(super) fn clone_with(&self, value: J::Value, clone: J::Value) -> JsResult<J> {
        let js = self.js;
        let copied = js.invoke(&clone, &js.undefined(), &[value])?;
        if !js.equal(&clone, &self.constant("cloneForIndexing")?) && js.type_of(&copied) == Type::Object {
            js.call_static(&self.constant("hostClones")?, "add", std::slice::from_ref(&copied))?;
        }
        Ok(copied)
    }

    fn exclude(&self, history: &J::Value, clone: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.call_static(&self.constant("hostClones")?, "has", &[clone])?) {
            let journal = self.journal(history)?;
            if !js.is_undefined(&journal) {
                self.disable(&journal)?;
            }
        }
        Ok(js.undefined())
    }

    fn invalidate(&self, history: &J::Value) -> JsResult<J> {
        let js = self.js;
        let journal = self.journal(history)?;
        if js.truthy(&js.opt_get_static(&journal, "taskWindow")?) {
            js.call_static(
                &js.global_value("Reflect")?,
                "deleteProperty",
                &[journal, js.string("taskWindow")],
            )?;
        }
        Ok(js.undefined())
    }
}
