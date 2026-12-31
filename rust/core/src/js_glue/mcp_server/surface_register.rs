//! Registration of the advanced MCP server's exports: SDK tools, defined agents and the
//! preferred runtime agents, each a uniquely named MCP tool within the export limits.

use super::{Js, JsResult};
use crate::mcp::exports::{self, Limit};

pub(super) fn register<J: Js>(js: J, hooks: &J::Value, context: &J::Value, limits: &J::Value) -> JsResult<J> {
    let options = js.get(context, "options")?;
    let catalog = js.get(&options, "tools")?;
    let schemas = if js.nullish(&catalog) {
        js.array(&[])?
    } else {
        js.call(&catalog, "schemas", &[])?
    };
    let schemas = if js.nullish(&schemas) { js.array(&[])? } else { schemas };
    let state = hook(js, hooks, "preferredState", std::slice::from_ref(&options))?;
    let agents = js.opt_get(&state, "agents")?;
    let agents = if js.nullish(&agents) { js.object()? } else { agents };
    let runtime = js.call(&js.global_value("Object")?, "entries", &[agents])?;
    validate(js, hooks, [&options, &schemas, &runtime], limits)?;
    tools(js, hooks, context, &schemas)?;
    defined_agents(js, hooks, context)?;
    runtime_agents(js, hooks, context, &runtime)?;
    Ok(js.undefined())
}

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

fn length<J: Js>(js: J, list: &J::Value) -> JsResult<J, f64> {
    Ok(js.numeric(&js.get(list, "length")?).unwrap_or_default())
}

fn number_text<J: Js>(js: J, value: J::Value) -> JsResult<J, String> {
    Ok(js
        .text(&js.call(&js.string(""), "concat", &[value])?)
        .unwrap_or_default())
}

fn validate<J: Js>(js: J, hooks: &J::Value, lists: [&J::Value; 3], limits: &J::Value) -> JsResult<J, ()> {
    let [options, schemas, runtime] = lists;
    let defined = js.get(options, "agents")?;
    let defined_count = if js.nullish(&defined) {
        0.0
    } else {
        length(js, &defined)?
    };
    let max = js.get(limits, "maxExports")?;
    if Limit::Count.exceeded(
        length(js, schemas)? + defined_count + length(js, runtime)?,
        js.numeric(&max).unwrap_or_default(),
    ) {
        let message = Limit::Count.message(number_text(js, max)?);
        return Err(js.error("RangeError", &message));
    }
    let mut summaries = Vec::new();
    if !js.nullish(&defined) {
        for agent in js.elements(&defined)? {
            summaries.push(js.record(&[
                ("name", js.get(&agent, "name")?),
                ("description", js.get(&agent, "description")?),
                ("agentId", js.get(&js.get(&agent, "agent")?, "id")?),
            ])?);
        }
    }
    let mut names = Vec::new();
    for entry in js.elements(runtime)? {
        names.push(js.record(&[("name", js.get(&entry, "0")?)])?);
    }
    let definitions = js.array(&[schemas.clone(), js.array(&summaries)?, js.array(&names)?])?;
    let bytes = hook(js, hooks, "serializedBytes", &[definitions])?;
    let max = js.get(limits, "maxDefinitionBytes")?;
    if Limit::Definitions.exceeded(
        js.numeric(&bytes).unwrap_or_default(),
        js.numeric(&max).unwrap_or_default(),
    ) {
        let message = Limit::Definitions.message(number_text(js, max)?);
        return Err(js.error("RangeError", &message));
    }
    Ok(())
}

/// Reserves an export name, rejecting a duplicate.
fn reserve<J: Js>(js: J, context: &J::Value, name: &J::Value) -> JsResult<J, ()> {
    let names = js.get(context, "names")?;
    if js.truthy(&js.call(&names, "has", std::slice::from_ref(name))?) {
        let name = number_text(js, name.clone())?;
        return Err(js.error("TypeError", &exports::duplicate(&name)));
    }
    js.call(&names, "add", std::slice::from_ref(name))?;
    Ok(())
}

// Each generated hook already returns a promise. Bind the two stable
// arguments once and forward the transport's live input and context.
fn register_tool<J: Js>(
    js: J,
    context: &J::Value,
    (name, config): (J::Value, J::Value),
    handler: J::Value,
) -> JsResult<J, ()> {
    js.call(&js.get(context, "server")?, "registerTool", &[name, config, handler])?;
    Ok(())
}

fn bind_handler<J: Js>(js: J, hooks: &J::Value, options: J::Value, (method, target): (&str, J::Value)) -> JsResult<J> {
    js.call(&js.get(hooks, method)?, "bind", &[js.undefined(), options, target])
}

fn tools<J: Js>(js: J, hooks: &J::Value, context: &J::Value, schemas: &J::Value) -> JsResult<J, ()> {
    let options = js.get(context, "options")?;
    for schema in js.elements(schemas)? {
        let name = js.get(&schema, "name")?;
        reserve(js, context, &name)?;
        let parameters = js.get(&schema, "parameters")?;
        let source = js.opt_call(&js.get(&options, "tools")?, "get", std::slice::from_ref(&name))?;
        let owner = if js.nullish(&source) {
            parameters.clone()
        } else {
            source
        };
        let input = hook(js, hooks, "captureInputSchema", &[parameters, owner])?;
        let config = js.record(&[("description", js.get(&schema, "description")?), ("inputSchema", input)])?;
        let call = bind_handler(js, hooks, options.clone(), ("callSdkTool", name.clone()))?;
        register_tool(js, context, (name, config), call)?;
    }
    Ok(())
}

fn defined_agents<J: Js>(js: J, hooks: &J::Value, context: &J::Value) -> JsResult<J, ()> {
    let options = js.get(context, "options")?;
    let agents = js.get(&options, "agents")?;
    if js.nullish(&agents) {
        return Ok(());
    }
    for agent in js.elements(&agents)? {
        let name = js.get(&agent, "name")?;
        hook(
            js,
            hooks,
            "assertIdentity",
            &[name.clone(), js.string("agent MCP tool name")],
        )?;
        reserve(js, context, &name)?;
        let definition = js.get(&agent, "agent")?;
        let mut description = js.get(&agent, "description")?;
        if js.nullish(&description) {
            description = js.get(&definition, "description")?;
        }
        if js.nullish(&description) {
            let agent_name = number_text(js, js.get(&definition, "name")?)?;
            description = js.string(&exports::description(&agent_name, true));
        }
        let input = hook(
            js,
            hooks,
            "captureInputSchema",
            &[js.parse(js.string(&exports::parameters(true).to_string()))?],
        )?;
        let config = js.record(&[("description", description), ("inputSchema", input)])?;
        let target = js.record(&[("definition", agent), ("request", js.get(context, "request")?)])?;
        let call = bind_handler(js, hooks, options.clone(), ("callAgent", target))?;
        register_tool(js, context, (name, config), call)?;
    }
    Ok(())
}

fn runtime_agents<J: Js>(js: J, hooks: &J::Value, context: &J::Value, entries: &J::Value) -> JsResult<J, ()> {
    let options = js.get(context, "options")?;
    for entry in js.elements(entries)? {
        let (name, agent) = (js.get(&entry, "0")?, js.get(&entry, "1")?);
        hook(
            js,
            hooks,
            "assertIdentity",
            &[name.clone(), js.string("agent MCP tool name")],
        )?;
        reserve(js, context, &name)?;
        let label = number_text(js, name.clone())?;
        let input = hook(
            js,
            hooks,
            "captureInputSchema",
            &[js.parse(js.string(&exports::parameters(false).to_string()))?],
        )?;
        let description = js.string(&exports::description(&label, false));
        let config = js.record(&[("description", description), ("inputSchema", input)])?;
        let target = js.record(&[("name", name.clone()), ("agent", agent)])?;
        let call = bind_handler(js, hooks, options.clone(), ("callRuntimeAgent", target))?;
        register_tool(js, context, (name, config), call)?;
    }
    Ok(())
}
