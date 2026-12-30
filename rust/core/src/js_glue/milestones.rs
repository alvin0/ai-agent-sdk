use super::{
    Js, JsResult,
    callback::{CallbackScope, bind_callback},
    iterable,
    promise::{Scope, promise},
};
use crate::memory::milestones::{Replay, splice};

pub(super) fn open<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let state = js.record(&[
        ("archive", js.get(args, "0")?),
        ("metrics", js.get(args, "1")?),
        ("isDisposed", js.get(args, "2")?),
        ("hooks", js.get(args, "3")?),
        ("owner", js.get(args, "4")?),
        ("pending", js.array(&[])?),
        ("completed", js.array(&[])?),
        ("completedThroughSeq", js.number(0.0)),
    ])?;
    let project = bind_callback(js, &state, move |[state, context, source]| {
        let projection = Projection {
            js,
            state,
            context,
            work: js.object()?,
        };
        promise(js, |scope| async move { projection.run(&scope, source).await })
    })?;
    js.record(&[
        ("project", project),
        ("pending", js.get_static(&state, "pending")?),
        ("completed", js.get_static(&state, "completed")?),
    ])
}

#[derive(Clone)]
struct Projection<J: Js> {
    js: J,
    state: J::Value,
    context: J::Value,
    work: J::Value,
}

impl<J: Js> Projection<J> {
    fn state(&self, name: &'static str) -> JsResult<J> {
        self.js.get_static(&self.state, name)
    }

    fn work(&self, name: &'static str) -> JsResult<J> {
        self.js.get_static(&self.work, name)
    }

    fn context(&self, name: &'static str) -> JsResult<J> {
        self.js.get_static(&self.context, name)
    }

    fn put(&self, key: &'static str, value: J::Value) -> JsResult<J, ()> {
        self.js.set_static(&self.work, key, &value)
    }

    fn hook(&self, method: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get_static(&self.state("hooks")?, method)?, &js.undefined(), args)
    }

    async fn run(&self, scope: &Scope<J>, source: J::Value) -> JsResult<J> {
        let js = self.js;
        let pending = self.state("pending")?;
        let completed = self.state("completed")?;
        let fingerprints = js.new_instance("Map", &[])?;
        if self.nonempty(&completed)? || self.nonempty(&pending)? {
            self.index(&fingerprints, &source, true)?;
        }
        self.put("fingerprints", fingerprints)?;
        let pending = js.call_static(&pending, "splice", &[js.number(0.0)])?;
        self.put("pending", pending.clone())?;
        self.put("messages", iterable::collect(js, &self.context("messages")?)?)?;
        if !self.nonempty(&pending)? && !self.nonempty(&completed)? {
            return self.work("messages");
        }
        let by_id = js.new_instance("Map", &[])?;
        self.index(&by_id, &self.context("messages")?, false)?;
        self.put("byId", by_id)?;
        let mut lifetime = CallbackScope::new(js);
        let callbacks = js.object()?;
        for name in [
            "selection",
            "balance",
            "description",
            "stage",
            "hasArchive",
            "archive",
            "disposed",
            "assertSignal",
            "skipped",
            "publish",
            "completedCount",
            "matches",
            "replace",
            "invalidate",
        ] {
            let projection = self.clone();
            let callback = lifetime.function(move |[value, _, _]| projection.effect(name, value))?;
            js.set_static(&callbacks, name, &callback)?;
        }
        let pending = self.hook(
            "agentTask",
            &[
                js.string("optimizerMilestones"),
                js.get_static(&pending, "length")?,
                callbacks,
                self.context("signal")?,
                js.boolean(true),
            ],
        );
        scope.wait_result(pending).await?;
        self.work("messages")
    }

    fn nonempty(&self, array: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        Ok(js.truthy(&js.get_static(array, "length")?))
    }

    fn index(&self, map: &J::Value, source: &J::Value, fingerprints: bool) -> JsResult<J, ()> {
        let js = self.js;
        for message in js.elements(source)? {
            let id = js.global_call("String", &[js.get_static(&message, "id")?])?;
            let value = if fingerprints {
                js.stringify(js.record(&[
                    ("content", js.get_static(&message, "content")?),
                    ("source", js.get_static(&message, "source")?),
                    ("role", js.get_static(&message, "role")?),
                ])?)?
            } else {
                message
            };
            js.call_static(map, "set", &[id, value])?;
        }
        Ok(())
    }

    fn effect(&self, name: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "selection" => self.selection(value),
            "balance" => self.balance(&value),
            "description" => self.work("milestone"),
            "stage" => self.stage(value),
            "hasArchive" => Ok(js.boolean(!js.is_undefined(&self.state("archive")?))),
            "archive" => js.invoke(
                &self.state("archive")?,
                &self.state("owner")?,
                &[
                    self.context("snapshot")?,
                    self.work("milestone")?,
                    self.context("signal")?,
                ],
            ),
            "disposed" => js.invoke(&self.state("isDisposed")?, &self.state("owner")?, &[]),
            "assertSignal" => js.call_static(&self.context("signal")?, "throwIfAborted", &[]),
            "skipped" => self.increment("skippedMilestones"),
            "publish" => self.publish(value),
            "completedCount" => js.get_static(&self.state("completed")?, "length"),
            "matches" => self.matches(value),
            "replace" => self.replace(value),
            _ => {
                js.call_static(&self.state("completed")?, "splice", &[value, js.number(1.0)])?;
                Ok(js.undefined())
            }
        }
    }

    fn selection(&self, slot: J::Value) -> JsResult<J> {
        let js = self.js;
        let milestone = get(js, &self.work("pending")?, slot)?;
        self.put("milestone", milestone.clone())?;
        let through = js.get_static(&milestone, "throughSeq")?;
        let entries = js.get_static(&self.context("snapshot")?, "entries")?;
        let last = js.call_static(&entries, "at", &[js.number(-1.0)])?;
        let last = js.opt_get_static(&last, "seq")?;
        let last = if js.nullish(&last) { js.number(0.0) } else { last };
        let completed = self.state("completedThroughSeq")?;
        let entries = js.get_static(&self.context("snapshot")?, "entries")?;
        let surface = self.hook("projectHistorySurface", &[entries])?;
        let mut rows = Vec::new();
        for node in js.elements(&surface)? {
            let message = js.get_static(&node, "message")?;
            rows.push(js.array(&[
                js.get_static(&node, "seq")?,
                js.get_static(&message, "id")?,
                js.boolean(js.equal(
                    &js.get_static(&js.get_static(&message, "source")?, "kind")?,
                    &js.string("app"),
                )),
            ])?);
        }
        let visible = iterable::collect(js, &js.call_static(&self.work("byId")?, "keys", &[])?)?;
        let mut covered = Vec::new();
        for group in js.elements(&self.state("completed")?)? {
            iterable::for_each(js, &js.get_static(&group, "targets")?, |id| {
                covered.push(id);
                Ok(())
            })?;
        }
        js.record(&[
            ("through", through),
            ("last", last),
            ("completedThrough", completed),
            ("surface", js.array(&rows)?),
            ("visible", visible),
            ("covered", js.array(&covered)?),
        ])
    }

    fn balance(&self, targets: &J::Value) -> JsResult<J> {
        let js = self.js;
        let by_id = self.work("byId")?;
        let mut selected = Vec::new();
        for id in js.elements(targets)? {
            selected.push(js.call_static(&by_id, "get", &[id])?);
        }
        let selected = js.array(&selected)?;
        self.put("selected", selected.clone())?;
        self.hook("balanced", &[selected])
    }

    fn stage(&self, text: J::Value) -> JsResult<J> {
        let js = self.js;
        let summary = self.hook(
            "createMessage",
            &[js.record(&[
                ("role", js.string("user")),
                ("source", js.record(&[("kind", js.string("user"))])?),
                (
                    "content",
                    js.array(&[js.record(&[("type", js.string("text")), ("text", text)])?])?,
                ),
            ])?],
        )?;
        self.put("summary", summary.clone())?;
        let tokens = |message| {
            self.hook("estimateMessageTokens", &[message])
                .map(|value| js.numeric(&value).unwrap_or(f64::NAN))
        };
        let mut cost = 0.0;
        for message in js.elements(&self.work("selected")?)? {
            cost += tokens(message)?;
        }
        Ok(js.number(cost - tokens(summary)?))
    }

    fn increment(&self, key: &'static str) -> JsResult<J> {
        let js = self.js;
        let metrics = self.state("metrics")?;
        let count = js.numeric(&js.get_static(&metrics, key)?).unwrap_or(f64::NAN);
        js.set_static(&metrics, key, &js.number(count + 1.0))?;
        Ok(js.undefined())
    }

    fn publish(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let targets = js.new_instance("Set", &[value])?;
        let fingerprints = self.work("fingerprints")?;
        let inputs = js.new_instance("Map", &[])?;
        iterable::for_each(js, &targets, |id| {
            let fingerprint = js.call_static(&fingerprints, "get", std::slice::from_ref(&id))?;
            js.call_static(&inputs, "set", &[id, fingerprint])?;
            Ok(())
        })?;
        let group = js.record(&[
            ("targets", targets),
            ("inputs", inputs),
            ("message", self.work("summary")?),
        ])?;
        js.call_static(&self.state("completed")?, "push", &[group])?;
        js.set_static(
            &self.state,
            "completedThroughSeq",
            &js.get_static(&self.work("milestone")?, "throughSeq")?,
        )?;
        self.increment("compactedMilestones")
    }

    fn matches(&self, slot: J::Value) -> JsResult<J> {
        let js = self.js;
        let group = get(js, &self.state("completed")?, slot)?;
        if js.is_undefined(&group) {
            return Ok(js.boolean(false));
        }
        let visible = js.new_instance("Set", &[])?;
        for message in js.elements(&self.work("messages")?)? {
            let id = js.global_call("String", &[js.get_static(&message, "id")?])?;
            js.call_static(&visible, "add", &[id])?;
        }
        let inputs = js.get_static(&group, "inputs")?;
        let fingerprints = self.work("fingerprints")?;
        let mut replay = Replay::default();
        iterable::for_each_until(js, &js.get_static(&group, "targets")?, |id| {
            let key = std::slice::from_ref(&id);
            replay.visit(js.truthy(&js.call_static(&visible, "has", key)?), || {
                Ok(js.equal(
                    &js.call_static(&fingerprints, "get", key)?,
                    &js.call_static(&inputs, "get", key)?,
                ))
            })
        })?;
        Ok(js.boolean(replay.valid()))
    }

    fn replace(&self, slot: J::Value) -> JsResult<J> {
        let js = self.js;
        let group = get(js, &self.state("completed")?, slot)?;
        if js.is_undefined(&group) {
            return Ok(js.undefined());
        }
        let targets = js.get_static(&group, "targets")?;
        let mut messages = self.work("messages")?;
        splice(
            &mut messages,
            |rows| {
                let contains = js.function(move |[message, _, _]| {
                    js.call_static(&targets, "has", &[js.get_static(&message, "id")?])
                })?;
                js.call_static(rows, "findIndex", &[contains]).map(Some)
            },
            |rows| {
                let targets = js.get_static(&group, "targets")?;
                let keep = js.function(move |[message, _, _]| {
                    Ok(js.boolean(!js.truthy(&js.call_static(&targets, "has", &[js.get_static(&message, "id")?])?)))
                })?;
                *rows = js.call_static(rows, "filter", &[keep])?;
                self.put("messages", rows.clone())
            },
            |rows, first| {
                js.call_static(
                    rows,
                    "splice",
                    &[first, js.number(0.0), js.get_static(&group, "message")?],
                )?;
                Ok(())
            },
        )?;
        Ok(js.undefined())
    }
}

fn get<J: Js>(js: J, source: &J::Value, key: J::Value) -> JsResult<J> {
    js.call_static(&js.global_value("Reflect")?, "get", &[source.clone(), key])
}
