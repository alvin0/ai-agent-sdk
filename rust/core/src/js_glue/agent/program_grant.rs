use super::{Js, JsResult, close_iterator, sync_iterator};
use crate::js_glue::{Type, callback::bind_callback};
use crate::tool::grant::access;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let grant = Grant { js, hooks };
    let first = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("selector") => grant.selector(first, true),
        Some("inherited") => {
            let allow = grant.freeze(js.call(&js.global_value("Array")?, "from", &[first])?)?;
            js.call(&grant.weak_set("inherited")?, "add", std::slice::from_ref(&allow))?;
            Ok(allow)
        }
        Some("capture") => grant.capture(first),
        Some("narrow") => grant.narrow(&first, &js.get(args, "2")?),
        Some("resolve") => grant.resolve(&first, &js.get(args, "2")?, (js.get(args, "3")?, js.get(args, "4")?)),
        Some("size") => grant.size_error(&first),
        _ => Err(js.error("TypeError", "Unknown program grant operation")),
    }
}

struct Grant<'a, J: Js> {
    js: J,
    hooks: &'a J::Value,
}

impl<J: Js> Grant<'_, J> {
    fn freeze(&self, value: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Object")?, "freeze", &[value])
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(self.hooks, key, args)
    }

    fn weak_set(&self, key: &str) -> JsResult<J> {
        let js = self.js;
        let value = js.get(self.hooks, key)?;
        if !js.is_undefined(&value) {
            return Ok(value);
        }
        let value = js.new_instance("WeakSet", &[])?;
        js.set(self.hooks, key, &value)?;
        Ok(value)
    }

    fn selector(&self, source: J::Value, default: bool) -> JsResult<J> {
        let value = self.freeze(self.js.record(&[("source", source)])?)?;
        if default {
            self.js
                .call(&self.weak_set("defaultSelectors")?, "add", std::slice::from_ref(&value))?;
        }
        Ok(value)
    }

    fn capture(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_array(&input)?
            && js.truthy(&js.call(&self.weak_set("inherited")?, "has", std::slice::from_ref(&input))?)
        {
            return Ok(input);
        }
        let entries = self.hook("arrayData", &[input, js.number(f64::from(access::ALLOW_ENTRIES))])?;
        let map = bind_callback(js, self.hooks, move |[hooks, entry, _]| {
            Grant { js, hooks: &hooks }.entry(entry)
        })?;
        self.freeze(js.call(&entries, "map", &[map])?)
    }

    fn entry(&self, entry: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.type_of(&entry) == Type::String && js.truthy(&entry) {
            if self.top_level(&entry)? {
                let message = js.call(&js.string("Cannot grant top-level control "), "concat", &[entry])?;
                return Err(js.throw(js.new_instance("TypeError", &[message])?));
            }
            return Ok(entry);
        }
        let selector = self.hook("objectValue", &[entry])?;
        let keys = js.call(&js.global_value("Reflect")?, "ownKeys", std::slice::from_ref(&selector))?;
        if !js.equal(&js.get(&keys, "length")?, &js.number(1.0)) {
            return Err(js.error("TypeError", "Expected a single source selector in allow"));
        }
        let source = self.hook("ownData", &[selector.clone(), js.string("source")])?;
        let source = self.hook("boundedText", &[source, js.number(f64::from(access::SOURCE_BYTES))])?;
        let default = js.truthy(&js.call(&self.weak_set("defaultSelectors")?, "has", &[selector])?);
        self.selector(source, default)
    }

    fn narrow(&self, entry: &J::Value, base: &J::Value) -> JsResult<J> {
        let js = self.js;
        let literal = js.type_of(entry) == Type::String;
        if literal && js.truthy(&js.call(base, "includes", std::slice::from_ref(entry))?) {
            return Ok(js.boolean(true));
        }
        let entry = entry.clone();
        let check = js.function(move |[item, _, _]| {
            Ok(js.boolean(
                js.type_of(&item) != Type::String
                    && access::narrows_source(
                        literal,
                        !literal && js.equal(&js.get(&item, "source")?, &js.get(&entry, "source")?),
                    ),
            ))
        })?;
        js.call(base, "some", &[check])
    }

    fn top_level(&self, name: &J::Value) -> JsResult<J, bool> {
        Ok(self
            .js
            .truthy(&self.hook("isTopLevelControl", std::slice::from_ref(name))?))
    }

    fn source_of(&self, tool: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.truthy(tool) {
            return Ok(tool.clone());
        }
        js.call(&js.get(self.hooks, "sourceOfTool")?, "get", std::slice::from_ref(tool))
    }

    fn catalog_get(&self, catalog: &J::Value, name: &J::Value) -> JsResult<J> {
        if self.js.nullish(catalog) {
            return Ok(self.js.undefined());
        }
        self.js.call(catalog, "get", std::slice::from_ref(name))
    }

    fn sources(&self, catalog: &J::Value) -> JsResult<J> {
        let js = self.js;
        let groups = js.new_instance("Map", &[])?;
        let names = js.opt_call(catalog, "names", &[])?;
        if js.nullish(&names) {
            return Ok(groups);
        }
        each(js, &names, |name| {
            let tool = self.catalog_get(catalog, &name)?;
            let source = self.source_of(&tool)?;
            if !js.truthy(&tool) || !js.truthy(&source) {
                return Ok(());
            }
            let group = js.call(&groups, "get", std::slice::from_ref(&source))?;
            if js.truthy(&group) {
                js.call(&group, "push", &[tool])?;
            } else {
                js.call(&groups, "set", &[source, js.array(&[tool])?])?;
            }
            Ok(())
        })?;
        Ok(groups)
    }

    fn resolve(
        &self,
        grant: &J::Value,
        catalog: &J::Value,
        (programs, candidate): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let result = js.new_instance("Map", &[])?;
        let tool = if js.is_undefined(&candidate) {
            js.undefined()
        } else {
            self.catalog_get(catalog, &candidate)?
        };
        let constraints = symbol_get(js, grant, &js.get(self.hooks, "grantConstraints")?)?;
        let scopes = if js.nullish(&constraints) {
            js.array(&[])?
        } else {
            js.call(&js.global_value("Array")?, "from", &[constraints])?
        };
        js.call(&scopes, "unshift", &[js.get(grant, "allow")?])?;
        let resolve = |name: J::Value, tool: J::Value| self.include(&result, (&scopes, &programs), (name, tool));
        if !js.is_undefined(&candidate) {
            resolve(candidate, tool)?;
            return Ok(result);
        }
        let mut sources = None;
        let allow = js.get(grant, "allow")?;
        each(js, &allow, |entry| {
            if js.type_of(&entry) == Type::String {
                let tool = self.catalog_get(catalog, &entry)?;
                return resolve(entry, tool);
            }
            if sources.is_none() {
                sources = Some(self.sources(catalog)?);
            }
            let Some(groups) = &sources else { return Ok(()) };
            let tools = js.call(groups, "get", &[js.get(&entry, "source")?])?;
            if js.nullish(&tools) {
                return Ok(());
            }
            each(js, &tools, |tool| resolve(js.get(&tool, "name")?, tool))
        })?;
        Ok(result)
    }

    fn include(
        &self,
        result: &J::Value,
        (scopes, programs): (&J::Value, &J::Value),
        (name, tool): (J::Value, J::Value),
    ) -> JsResult<J, ()> {
        let js = self.js;
        let program = js.truthy(&js.call(programs, "has", std::slice::from_ref(&name))?);
        if !access::callable(program, !program && self.top_level(&name)?) {
            return Ok(());
        }
        let checks = js
            .elements(scopes)?
            .into_iter()
            .map(|scope| self.matches(&scope, &name, &tool));
        if access::permitted(checks)? {
            js.call(result, "set", &[name, tool])?;
        }
        Ok(())
    }

    fn matches(&self, entries: &J::Value, name: &J::Value, tool: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let source = self.source_of(tool)?;
        let data = js.record(&[
            ("name", name.clone()),
            ("tool", tool.clone()),
            ("source", source),
            ("hooks", self.hooks.clone()),
        ])?;
        let check = bind_callback(js, &data, move |[data, entry, _]| match_entry(js, &data, entry))?;
        Ok(js.truthy(&js.call(entries, "some", &[check])?))
    }

    fn size_error(&self, tools: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js
            .numeric(&js.get(tools, "size")?)
            .is_some_and(|size| size <= f64::from(access::CHILDREN))
        {
            return Ok(js.undefined());
        }
        let values = js.call(tools, "values", &[])?;
        let values = js.call(&js.global_value("Array")?, "from", &[values])?;
        let mut size = 0;
        for value in js.elements(&values)? {
            size += usize::from(!js.is_undefined(&value));
        }
        if let Some(message) = access::too_large(size) {
            js.record(&[
                ("code", js.string("PROGRAM_GRANT_TOO_LARGE")),
                ("message", js.string(&message)),
            ])
        } else {
            Ok(js.undefined())
        }
    }
}

fn match_entry<J: Js>(js: J, data: &J::Value, entry: J::Value) -> JsResult<J> {
    if js.type_of(&entry) == Type::String {
        return Ok(js.boolean(js.equal(&entry, &js.get(data, "name")?)));
    }
    if !js.equal(&js.get(&entry, "source")?, &js.get(data, "source")?) {
        return Ok(js.boolean(false));
    }
    let hooks = js.get(data, "hooks")?;
    let grant = Grant { js, hooks: &hooks };
    let is_default = js.truthy(&js.call(&grant.weak_set("defaultSelectors")?, "has", &[entry])?);
    let tool = js.get(data, "tool")?;
    let generated = is_default && js.truthy(&tool) && js.truthy(&grant.hook("isGeneratedControl", &[tool])?);
    Ok(js.boolean(access::source_selects(!is_default, generated)))
}

pub(super) fn symbol_get<J: Js>(js: J, object: &J::Value, key: &J::Value) -> JsResult<J> {
    js.call(&js.global_value("Reflect")?, "get", &[object.clone(), key.clone()])
}

fn each<J: Js>(js: J, iterable: &J::Value, mut callback: impl FnMut(J::Value) -> JsResult<J, ()>) -> JsResult<J, ()> {
    let iterator = sync_iterator(js, iterable)?;
    let next = js.get(&iterator, "next")?;
    loop {
        let item = js.invoke(&next, &iterator, &[])?;
        if js.truthy(&js.get(&item, "done")?) {
            return Ok(());
        }
        if let Err(error) = callback(js.get(&item, "value")?) {
            let error = js.caught(error)?;
            close_iterator(js, &iterator);
            return Err(js.throw(error));
        }
    }
}
