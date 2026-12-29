//! Only reuse a request's widths when the registered tools are identical,
//! in order, and all catalog methods still have their original identities.
use super::{Args, Js, JsResult, Run};
use crate::js_glue::callback::member;
use crate::js_glue::iterable;
use crate::js_glue::tool_flow::classify;
impl<J: Js> Run<J> {
    fn custom_catalog(&self, source: &J::Value) -> JsResult<J, bool> {
        let j = self.js;
        if !j.truthy(source) || j.has(source, "experimentalForRequest")? {
            return Ok(true);
        }
        let keys = ["names", "schemas", "executionMode"];
        for key in keys {
            if j.owns_slot(source, key)? {
                return Ok(true);
            }
        }
        let host = self.parent("host")?;
        let prototype = j.get_static(&j.get_static(&host, "ToolRegistry")?, "prototype")?;
        for (key, original) in keys.into_iter().zip(j.read_slots(&host, keys)?) {
            if !j.equal(&j.get_static(&prototype, key)?, &original) {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub(super) fn pin_turn(&self) -> JsResult<J> {
        let j = self.js;
        let source = self.get("source")?;
        let table = self.host("registryTable", &[source.clone(), j.boolean(true)])?;
        if !j.truthy(&table) || self.custom_catalog(&source)? {
            return Ok(j.undefined());
        }
        let order = self.get("catalog")?;
        let mut same = j.equal(&j.opt_get_static(&order, "length")?, &j.get_static(&table, "size")?);
        let mut index = 0;
        let mut valid = true;
        let captured = self.field("host", "captured")?;
        iterable::for_each_until(j, &j.call_static(&table, "values", &[])?, |tool| {
            valid = j.truthy(&j.call_static(&captured, "has", std::slice::from_ref(&tool))?);
            if valid && same {
                same = j.equal(&j.get(&order, &index.to_string())?, &tool);
                index += 1;
            }
            Ok(valid)
        })?;
        if !valid {
            return Ok(j.undefined());
        }
        if same {
            self.get("pinned")
        } else {
            j.new_instance("Map", &[table])
        }
    }
    fn catalog_widths(&self, request: J::Value, schemas: J::Value, tools: &J::Value) -> JsResult<J> {
        let j = self.js;
        let [bytes, forced] = j.read_slots(&self.state, ["bytes", "forcedSystem"])?;
        let name = j.entry("turnSchemaName", |j, [tool, ..]| j.get_static(&tool, "name"))?;
        let names = j.call_static(tools, "map", &[name])?;
        // Mapping may observe tool getters even when there is no byte cap.
        if j.is_undefined(&bytes) {
            return j.object();
        }
        // Program facts append the clarification capability after the caller's tools.
        if j.truthy(&self.get("question")?) {
            let ask = crate::agent_mode::control_names::REQUEST_USER_INPUT;
            j.call_static(&names, "push", &[j.string(ask)])?;
        }
        let state = j.record_static(&[
            ("host", self.field("host", "inputHost")?),
            ("bytes", bytes),
            ("base", request),
            ("schemas", schemas),
            ("byName", names),
            ("forcedSystem", forced),
        ])?;
        Self::new(j, state).program_widths()
    }
    fn request_limit(&self, request: J::Value) -> JsResult<J> {
        let j = self.js;
        let [bytes, forced] = j.read_slots(&self.state, ["bytes", "forcedSystem"])?;
        if j.is_undefined(&bytes) {
            return Ok(bytes);
        }
        let state = j.record_static(&[
            ("host", self.field("host", "inputHost")?),
            ("bytes", bytes),
            ("forcedSystem", forced),
        ])?;
        Self::new(j, state).measure_request(&request)
    }
    pub(super) fn catalog_host(&self) -> JsResult<J> {
        let j = self.js;
        let [table, pinned, programs, source] = j.read_slots(&self.state, ["table", "pinned", "programs", "source"])?;
        let program = !j.is_undefined(&programs);
        let plan = crate::run_engine::stage_request::CatalogPlan::new(
            program,
            j.truthy(&pinned),
            || j.truthy(&table),
            || !j.nullish(&source),
        );
        self.put("dynamic", &source)?;
        self.put("requestTools", &pinned)?;
        let mut limit = j.undefined();
        if plan.measure_pinned {
            let widths = self.catalog_widths(self.get("request")?, self.get("modelTools")?, &self.get("catalog")?)?;
            limit = j.get_static(&widths, "requestLimit")?;
            self.put("fixedWidths", &widths)?;
        }
        if j.nullish(&limit) {
            limit = self.request_limit(self.get("request")?)?;
        }
        j.record_static(&[
            ("capture", if plan.capture { j.boolean(true) } else { j.undefined() }),
            ("limit", limit),
            (
                "source",
                if program {
                    bind_pair!(self, turn_source)?
                } else {
                    j.undefined()
                },
            ),
            (
                "plainSource",
                if program {
                    bind_pair!(self, plain_source)?
                } else {
                    j.undefined()
                },
            ),
            (
                "captureRequestCatalog",
                if plan.refresh {
                    bind_pair!(self, capture_request)?
                } else {
                    j.undefined()
                },
            ),
        ])
    }
    fn turn_source(&self, [name, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let table = self.get("requestTools")?;
        if j.truthy(&table) {
            return j.call_static(&table, "get", &[name]);
        }
        let source = self.get("source")?;
        if j.nullish(&source) {
            Ok(j.undefined())
        } else {
            // int32y run-turn-policy.ts:53
            j.call_labeled(&source, ("get", "source?.get"), &[name])
        }
    }
    fn plain_source(&self, [name, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let mut table = self.get("requestTools")?;
        if j.nullish(&table) {
            table = self.host("registryTable", &[self.get("source")?, j.boolean(true)])?;
        }
        if j.nullish(&table) {
            Ok(j.undefined())
        } else {
            j.call_static(&table, "get", &[name])
        }
    }
    fn capture_request(&self, [signal, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let pinned = self.get("pinned")?;
        if j.truthy(&pinned) {
            let current = self.pin_turn()?;
            self.put("requestTools", &current)?;
            if j.equal(&current, &pinned) && !j.is_undefined(&self.get("programs")?) {
                let [tools, schemas, all, widths] =
                    j.read_slots(&self.state, ["catalog", "schemas", "modelTools", "fixedWidths"])?;
                let result = j.record_static(&[
                    ("tools", tools),
                    ("schemas", schemas),
                    ("mode", j.entry("tool-classify", classify)?),
                    ("allSchemas", all),
                ])?;
                j.spread(&result, widths)?;
                return Ok(result);
            }
        }
        let captured = self.current_tools(signal)?;
        let program = !j.is_undefined(&self.get("programs")?);
        let all = self.merge_schemas(&j.get_static(&captured, "schemas")?, program, j.truthy(&pinned))?;
        let request = self.get("request")?;
        j.get_static(&request, "tools")?;
        let sized = j.object()?;
        j.copy_except(&sized, &request, &["tools"])?;
        if j.numeric(&j.get_static(&all, "length")?) != Some(0.0) {
            j.set_static(&sized, "tools", &all)?;
        }
        j.set_static(&captured, "allSchemas", &all)?;
        if program {
            let widths = self.catalog_widths(sized, all, &j.get_static(&captured, "tools")?)?;
            j.spread(&captured, widths)?;
        } else {
            j.set_static(&captured, "requestLimit", &self.request_limit(sized)?)?;
        }
        Ok(captured)
    }
    fn current_tools(&self, signal: J::Value) -> JsResult<J> {
        let j = self.js;
        let table = self.get("requestTools")?;
        if j.truthy(&table) {
            let array = j.global_value("Array")?;
            let values = || j.call_static(&table, "values", &[]);
            return j.record_static(&[
                ("tools", member(j, &array, "from")?(&[values()?])?),
                (
                    "schemas",
                    member(j, &array, "from")?(&[values()?, self.field("host", "toolSchema")?])?,
                ),
                ("mode", j.entry("tool-classify", classify)?),
            ]);
        }
        let dynamic = self.get("dynamic")?;
        if !j.is_undefined(&dynamic) {
            return self.capture_custom(dynamic, signal);
        }
        j.record_static(&[
            ("tools", j.array(&[])?),
            ("schemas", j.array(&[])?),
            ("mode", j.entry("exclusiveMode", |j, _| Ok(j.string("exclusive")))?),
        ])
    }
    /// Read what an application catalog offers for this request. It may answer
    /// with a pinned catalog of its own.
    fn capture_custom(&self, source: J::Value, signal: J::Value) -> JsResult<J> {
        let j = self.js;
        let pin = j.opt_call_labeled(
            &source,
            ("experimentalForRequest", "source.experimentalForRequest"),
            &[signal],
        )?;
        let catalog = if j.nullish(&pin) { source } else { pin };
        let mut tools = vec![];
        iterable::for_each(j, &j.call_labeled(&catalog, ("names", "catalog.names"), &[])?, |name| {
            let tool = j.call_labeled(&catalog, ("get", "catalog.get"), &[name])?;
            if !j.is_undefined(&tool) {
                tools.push(tool);
            }
            Ok(())
        })?;
        let schemas = j.call_labeled(&catalog, ("schemas", "catalog.schemas"), &[])?;
        let state = j.record_static(&[("host", self.parent("host")?), ("catalog", catalog)])?;
        let mode = bind_pair!(Self::new(j, state), custom_mode)?;
        j.record_static(&[("tools", j.array(&tools)?), ("schemas", schemas), ("mode", mode)])
    }
    /// The built-in registry dispatches to the current callback, even after a
    /// replacement during parsing. Custom modes keep their own receiver.
    fn custom_mode(&self, [tool, args, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let catalog = self.get("catalog")?;
        let method = j.get_static(&catalog, "executionMode")?;
        if j.equal(&method, &self.field("host", "executionMode")?)
            && let Some(current) = self.registered_tool(&catalog, &tool)?
        {
            return classify(j, [current, args, j.undefined()]);
        }
        let call = j.get_static(&method, "call")?;
        let name = j.get_static(&tool, "name")?;
        j.invoke(&call, &method, &[catalog, name, args])
            .or_else(|error| j.member_failure(&call, "method.call", error))
    }
    fn registered_tool(&self, catalog: &J::Value, tool: &J::Value) -> JsResult<J, Option<J::Value>> {
        let j = self.js;
        let table = j.call_static(
            &self.field("host", "catalogIdentities")?,
            "get",
            std::slice::from_ref(catalog),
        )?;
        if !j.is_instance(&table, &j.global_value("Map")?)? {
            return Ok(None);
        }
        let current = j.call_static(&table, "get", &[j.get_static(tool, "name")?])?;
        if j.is_undefined(&current) {
            return Ok(None);
        }
        let captured = self.field("host", "captured")?;
        let known = j.truthy(&j.call_static(&captured, "has", std::slice::from_ref(&current))?);
        Ok(known.then_some(current))
    }
    fn merge_schemas(&self, schemas: &J::Value, program: bool, pinned: bool) -> JsResult<J> {
        let j = self.js;
        let name = j.entry("turnSchemaName", |j, [tool, ..]| j.get_static(&tool, "name"))?;
        let names = j.new_instance("Set", &[j.call_static(schemas, "map", &[name])?])?;
        let mut extras = self.get("modelTools")?;
        if pinned {
            let slice = member(j, &extras, "slice")?;
            extras = slice(&[self.field("catalog", "length")?])?;
        }
        let mut all = vec![];
        iterable::for_each(j, schemas, |v| {
            all.push(v);
            Ok(())
        })?;
        if program {
            let filter = j.entry("extraSchema", |j, [names, schema, _]| {
                Ok(j.boolean(!j.truthy(&member(j, &names, "has")?(&[j.get_static(&schema, "name")?])?)))
            })?;
            let keep = j.bind_private(&filter, &[j.undefined(), names])?;
            extras = j.call_static(&extras, "filter", &[keep])?;
        }
        iterable::for_each(j, &extras, |v| {
            all.push(v);
            Ok(())
        })?;
        j.array(&all)
    }
}
