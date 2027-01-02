//! A run pins only immutable tool identities. Each request still captures the
//! current schemas, including a possible paired capture of an empty catalog.
use super::{Args, Js, JsResult, Run};
use crate::js_glue::callback::member;
impl<J: Js> Run<J> {
    fn set_schemas(&self, schemas: &J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let request = self.get("request")?;
        if j.is_undefined(schemas) || j.numeric(&j.get_static(schemas, "length")?) == Some(0.0) {
            self.host("deleteTools", &[request])?;
        } else {
            j.set_static(&request, "tools", schemas)?;
        }
        Ok(())
    }
    pub(super) fn project(&self, [slots, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let names = j.call_static(
            &self.get("tools")?,
            "map",
            &[j.function(move |[tool, ..]| j.get_static(&tool, "name"))?],
        )?;
        let all = j.new_instance("Set", &[names])?;
        let visible = j.new_instance(
            "Set",
            &[j.call_static(
                &slots,
                "map",
                &[self.bind(|s, [slot, ..]| s.js.opt_get_static(&s.index(&s.get("tools")?, slot)?, "name"))?],
            )?],
        )?;
        let schemas = self.field("request", "tools")?;
        let filtered = if j.nullish(&schemas) {
            j.undefined()
        } else {
            let keep = self
                .child(&[("all", all), ("visible", visible)])?
                .bind(|s, [schema, ..]| {
                    let j = s.js;
                    let has = |k| member(j, &s.get(k)?, "has")?(&[j.get_static(&schema, "name")?]);
                    Ok(j.boolean(!j.truthy(&has("all")?) || j.truthy(&has("visible")?)))
                })?;
            j.call_static(&schemas, "filter", &[keep])?
        };
        self.set_schemas(&filtered)?;
        Ok(j.undefined())
    }
    fn prior(&self, tools: &J::Value) -> JsResult<J> {
        let j = self.js;
        let pin = self.get("pin")?;
        if j.is_undefined(&pin)
            || !j.equal(
                &j.get_static(&self.field("pin", "tools")?, "length")?,
                &j.get_static(tools, "length")?,
            )
        {
            return Ok(j.undefined());
        }
        let same = self.bind(|s, [tool, index, ..]| {
            Ok(s.js.boolean(s.js.equal(&s.index(&s.field("pin", "tools")?, index)?, &tool)))
        })?;
        Ok(if j.truthy(&j.call_static(tools, "every", &[same])?) {
            pin
        } else {
            j.undefined()
        })
    }
    fn facts(&self, tools: &J::Value, prior: &J::Value) -> JsResult<J> {
        let j = self.js;
        let owner = self.direct("programHost")?;
        let rows = j.opt_get_static(prior, "rows")?;
        if !j.nullish(&rows) {
            return Ok(rows);
        }
        if !j.truthy(&owner) {
            return Ok(owner);
        }
        let generation = j.get_static(&owner, "generation")?;
        if j.nullish(&self.get("facts")?) {
            self.put("facts", &j.new_instance("WeakMap", &[])?)?;
        }
        self.host("programToolFacts", &[tools.clone(), generation, self.get("facts")?])
    }
    fn pin_catalog(
        &self,
        (tools, facts): (&J::Value, &J::Value),
        question: &J::Value,
        effect: &J::Value,
    ) -> JsResult<J, ()> {
        let j = self.js;
        let immutable =
            self.bind(|s, [tool, ..]| s.js.call_static(&s.field("host", "immutableTools")?, "has", &[tool]))?;
        let next =
            if j.truthy(facts) && j.is_undefined(question) && j.truthy(&j.call_static(tools, "every", &[immutable])?) {
                j.record_static(&[
                    ("version", j.get_static(effect, "id")?),
                    ("tools", j.call_static(tools, "slice", &[])?),
                    ("rows", facts.clone()),
                ])?
            } else {
                j.undefined()
            };
        self.put("pin", &next)
    }
    fn snapshot(&self, captured: &J::Value, paired: bool, (prior, facts): (&J::Value, &J::Value)) -> JsResult<J> {
        let j = self.js;
        let out = j.object()?;
        let advertised = j.get_static(captured, "advertised")?;
        if !j.is_undefined(&advertised) {
            j.set_static(&out, "advertised", &advertised)?;
        }
        if paired {
            j.set_static(&out, "paired", &j.boolean(true))?;
        }
        j.set_static(&out, "requestLimit", &j.get_static(captured, "requestLimit")?)?;
        if !j.is_undefined(&j.get_static(captured, "programRequestWidth")?) {
            j.set_static(
                &out,
                "programRequestWidth",
                &j.get_static(captured, "programRequestWidth")?,
            )?;
        }
        if j.truthy(prior) {
            j.set_static(&out, "tools", &j.array(&[])?)?;
            let version = j.get_static(prior, "version")?;
            let generations = j.call_static(
                &j.get_static(prior, "rows")?,
                "map",
                &[j.function(move |[row, ..]| j.get_static(&row, "generation"))?],
            )?;
            j.set_static(
                &out,
                "catalogRef",
                &j.record_static(&[("version", version), ("generations", generations)])?,
            )?;
        } else {
            j.set_static(
                &out,
                "tools",
                &self.host(
                    "toolRegistrations",
                    &[j.get_static(captured, "tools")?, j.boolean(true)],
                )?,
            )?;
            if j.truthy(facts) {
                j.set_static(&out, "programFacts", facts)?;
            }
        }
        Ok(out)
    }
    pub(super) fn catalog(&self, effect: &J::Value) -> JsResult<J> {
        let j = self.js;
        if let Some(reply) = self.capture(effect, false)? {
            return Ok(reply);
        }
        self.capture(effect, true)?
            .ok_or_else(|| j.error("Error", "Repeated catalog pairing"))
    }
    fn capture(&self, effect: &J::Value, paired: bool) -> JsResult<J, Option<J::Value>> {
        let j = self.js;
        let context = !paired && j.equal(&j.get_static(effect, "contextOnly")?, &j.boolean(true));
        // int32y run-engine-effects.ts:230
        let captured = j.opt_call_labeled(
            &self.parent("direct")?,
            ("captureRequestCatalog", "direct?.captureRequestCatalog"),
            &[
                self.get("runSignal")?,
                j.boolean(context),
                j.get_static(effect, "dispatch")?,
                j.get_static(effect, "disableChoice")?,
            ],
        )?;
        if j.is_undefined(&captured) {
            return Err(j.error("Error", "Missing request catalog capability"));
        }
        let question = j.opt_get_static(&self.direct("programHost")?, "question")?;
        let tools = if j.is_undefined(&question) {
            j.get_static(&captured, "tools")?
        } else {
            // Native spread errors and iterator protocol are engine specific.
            self.host("appendTool", &[captured.clone(), question.clone()])?
        };
        self.put("tools", &tools)?;
        self.put("catalogMode", &j.get_static(&captured, "mode")?)?;
        if j.numeric(&j.get_static(&j.get_static(&captured, "allSchemas")?, "length")?) == Some(0.0) {
            self.set_schemas(&j.undefined())?;
        } else {
            j.set_static(&self.get("request")?, "tools", &j.get_static(&captured, "allSchemas")?)?;
        }
        let prior = self.prior(&tools)?;
        let facts = self.facts(&tools, &prior)?;
        let pair = j.equal(&j.get_static(effect, "pairIfEmpty")?, &j.boolean(true));
        let (id, snapshot) = if context && !j.is_undefined(&facts) {
            let test = j.function(move |[row, ..]| j.get_static(&row, "context"))?;
            let render = j.truthy(&j.call_static(&facts, "some", &[test])?);
            if !render && pair {
                return Ok(None);
            }
            (
                j.get_static(effect, "id")?,
                j.record_static(&[
                    ("tools", j.array(&[])?),
                    ("programFacts", if render { facts } else { j.array(&[])? }),
                ])?,
            )
        } else {
            self.pin_catalog((&tools, &facts), &question, effect)?;
            (
                j.get_static(effect, "id")?,
                self.snapshot(&captured, paired, (&prior, &facts))?,
            )
        };
        Ok(Some(j.record_static(&[
            ("kind", j.string("modelCatalogCaptured")),
            ("id", id),
            ("snapshot", snapshot),
        ])?))
    }
}
