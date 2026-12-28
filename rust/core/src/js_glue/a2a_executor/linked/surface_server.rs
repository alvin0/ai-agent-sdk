//! a2a server helpers: task, status and message construction, session runs, Agent Card
//! creation and security checks, cleanup reports and server assembly.

use super::surface::{call_mapped, cleanup_failure, number_text, utf8_bytes};
use super::surface_client::report;
use super::{Js, JsResult, policy};
use crate::js_glue::promise::promise;

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "initialTask" => initial_task(js, &input("0")?, hooks),
        "taskIdentity" => identity(js, &input("0")?),
        "status" => {
            let status = policy(js, "status", &[input("0")?, iso_now(js)?])?;
            js.set(&status, "message", &input("1")?)?;
            Ok(status)
        }
        "agentMessage" => agent_message(js, &input("0")?, input("1")?, hooks),
        "requiredRegistry" => {
            let registry = input("0")?;
            if js.is_undefined(&registry) {
                return Err(js.error("TypeError", "A2A executor requires registry"));
            }
            Ok(registry)
        }
        "errorMessage" => {
            let error = input("0")?;
            if js.is_instance(&error, &js.global_value("Error")?)? {
                return js.get(&error, "message");
            }
            js.invoke(&js.global_value("String")?, &js.undefined(), &[error])
        }
        "conversationId" => conversation_id(js, input("0")?),
        "disposeReport" => dispose_report(js, [input("0")?, input("1")?, input("2")?], hooks),
        "runSession" => run_session(js, inputs.clone(), hooks.clone()),
        "partsToContent" => parts_to_content(js, &input("0")?),
        "agentCard" => agent_card(js, &input("0")?, &input("1")?, hooks),
        "security" => call_mapped(js, "security", &[input("0")?, input("1")?], "A2A security "),
        "createServer" => create_server(js, &input("0")?, hooks),
        _ => Err(js.error("TypeError", "Unknown A2A surface operation")),
    }
}

fn iso_now<J: Js>(js: J) -> JsResult<J> {
    js.call(&js.new_instance("Date", &[])?, "toISOString", &[])
}

fn identity<J: Js>(js: J, context: &J::Value) -> JsResult<J> {
    js.record(&[
        ("contextId", js.get(context, "contextId")?),
        ("taskId", js.get(context, "taskId")?),
    ])
}

fn initial_task<J: Js>(js: J, context: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let existing = js.get(context, "task")?;
    if !js.nullish(&existing) {
        return Ok(existing);
    }
    let task = policy(js, "task", &[identity(js, context)?, iso_now(js)?])?;
    let status = js.get(&task, "status")?;
    if !js.is_undefined(&status) {
        let state = js.get(&js.get(hooks, "TaskState")?, "TASK_STATE_SUBMITTED")?;
        js.set(&status, "state", &state)?;
        js.set(&status, "message", &js.undefined())?;
    }
    let message = js.invoke(
        &js.global_value("structuredClone")?,
        &js.undefined(),
        &[js.get(context, "userMessage")?],
    )?;
    js.set(&task, "history", &js.array(&[message])?)?;
    js.set(&task, "metadata", &js.get(&js.get(context, "request")?, "metadata")?)?;
    Ok(task)
}

fn agent_message<J: Js>(js: J, context: &J::Value, text: J::Value, hooks: &J::Value) -> JsResult<J> {
    let id = js.call(&js.global_value("crypto")?, "randomUUID", &[])?;
    let message = policy(js, "agentMessage", &[identity(js, context)?, id, text])?;
    for part in js.elements(&js.get(&message, "parts")?)? {
        js.set(&part, "metadata", &js.undefined())?;
    }
    js.set(&message, "role", &js.get(&js.get(hooks, "Role")?, "ROLE_AGENT")?)?;
    js.set(&message, "metadata", &js.undefined())?;
    Ok(message)
}

fn conversation_id<J: Js>(js: J, key: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let bytes = js.call(&js.new_instance("TextEncoder", &[])?, "encode", &[key])?;
        let subtle = js.get(&js.global_value("crypto")?, "subtle")?;
        let digest = scope
            .wait_result(js.call(&subtle, "digest", &[js.string("SHA-256"), bytes]))
            .await?;
        let view = js.new_instance("Uint8Array", &[digest])?;
        let hex: String = js.copy_bytes(&view)?.iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(js.string(&format!("a2a-{hex}")))
    })
}

fn dispose_report<J: Js>(js: J, [status, already, error]: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    let phase = js.text(&status).unwrap_or_default();
    let error = if js.is_undefined(&error) && phase != "disposed" {
        let timed_out = phase == "timed-out";
        let code = if timed_out {
            "A2A_DISPOSE_TIMEOUT"
        } else {
            "A2A_DISPOSE_FAILED"
        };
        let message = if timed_out {
            "A2A executor cleanup timed out"
        } else {
            "A2A executor cleanup failed"
        };
        cleanup_failure(
            js,
            hooks,
            [js.string(code), js.string("a2a-dispose"), js.string(message)],
        )?
    } else {
        error
    };
    report(js, ("alreadyDisposed", status, already), error)
}

fn run_session<J: Js>(js: J, inputs: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let execution = js.get_static(&inputs, "0")?;
        let options = js.get_static(&inputs, "1")?;
        let context = js.get(&execution, "context")?;
        let signal = js.get(&execution, "taskSignal")?;
        let user = js.get(&context, "userMessage")?;
        let source = js.record(&[
            ("kind", js.string("a2a-message")),
            ("contextId", js.get(&context, "contextId")?),
            ("messageId", js.get(&user, "messageId")?),
            ("taskId", js.get(&context, "taskId")?),
        ])?;
        let content = parts_to_content(js, &js.get(&user, "parts")?)?;
        let input = js.call(
            &hooks,
            "createUserMessage",
            &[js.record(&[("content", content), ("source", source)])?],
        )?;
        let state = js.record(&[
            ("session", js.get(&execution, "session")?),
            ("input", input),
            ("signal", signal.clone()),
        ])?;
        let run = crate::js_glue::callback::bind_callback(js, &state, move |[state, _, _]| {
            let run_options = js.record(&[("signal", js.get(&state, "signal")?)])?;
            js.call(
                &js.get(&state, "session")?,
                "run",
                &[js.get(&state, "input")?, run_options],
            )
        })?;
        let effect = js.call(&hooks, "runA2AEffect", &[js.string("runSession"), run, signal.clone()]);
        let response = scope.wait_result(effect).await?;
        js.call(&signal, "throwIfAborted", &[])?;
        let outcome = js.get(&response, "outcome")?;
        if !js.truthy(&js.get(&outcome, "completed")?) {
            let reason = js.get(&outcome, "reason")?;
            let kind = js.text(&js.get(&reason, "kind")?).unwrap_or_default();
            let detail = if kind == "error" {
                js.text(&js.get(&js.get(&reason, "failure")?, "message")?)
                    .unwrap_or_default()
            } else {
                format!("agent run ended with {kind}")
            };
            return Err(js.error("Error", &detail));
        }
        publish(js, &execution, (&options, &response), &hooks)
    })
}

fn publish<J: Js>(
    js: J,
    execution: &J::Value,
    (options, response): (&J::Value, &J::Value),
    hooks: &J::Value,
) -> JsResult<J> {
    let text = js.get(response, "text")?;
    let max = js.get(options, "maxOutputBytes")?;
    if js.numeric(&utf8_bytes(js, text.clone())?).unwrap_or_default() > js.numeric(&max).unwrap_or_default() {
        let message = format!("A2A response exceeds the {}-byte limit", number_text(js, &max)?);
        return Err(js.error("Error", &message));
    }
    let context = js.get(execution, "context")?;
    let bus = js.get(execution, "eventBus")?;
    let events = js.get(hooks, "AgentEvent")?;
    let reply = agent_message(js, &context, text.clone(), hooks)?;
    let id = js.call(&js.global_value("crypto")?, "randomUUID", &[])?;
    let artifact = policy(
        js,
        "artifact",
        &[identity(js, &context)?, js.get(options, "agentName")?, id, text],
    )?;
    let item = js.get(&artifact, "artifact")?;
    let part = js.get(&js.get(&item, "parts")?, "0")?;
    for record in [&artifact, &item, &part] {
        js.set(record, "metadata", &js.undefined())?;
    }
    js.call(&bus, "publish", &[js.call(&events, "artifactUpdate", &[artifact])?])?;
    let status = policy(js, "status", &[js.string("completed"), iso_now(js)?])?;
    js.set(&status, "message", &reply)?;
    let update = js.record(&[
        ("taskId", js.get(&context, "taskId")?),
        ("contextId", js.get(&context, "contextId")?),
        ("status", status),
        ("metadata", js.undefined()),
    ])?;
    js.call(&bus, "publish", &[js.call(&events, "statusUpdate", &[update])?])?;
    Ok(js.undefined())
}

/// Raw parts travel to the Rust policy as base64 text.
fn parts_to_content<J: Js>(js: J, parts: &J::Value) -> JsResult<J> {
    let mut mapped = Vec::new();
    for part in js.elements(parts)? {
        let content = js.get(&part, "content")?;
        let raw = !js.nullish(&content) && js.text(&js.get(&content, "$case")?).as_deref() == Some("raw");
        if !raw {
            mapped.push(part);
            continue;
        }
        let buffer = js.call(&js.global_value("Buffer")?, "from", &[js.get(&content, "value")?])?;
        let encoded = js.call(&buffer, "toString", &[js.string("base64")])?;
        let copy = js.object()?;
        js.spread(&copy, part)?;
        js.set(
            &copy,
            "content",
            &js.record(&[("$case", js.string("raw")), ("value", encoded)])?,
        )?;
        mapped.push(copy);
    }
    policy(js, "partsToContent", &[js.array(&mapped)?])
}

fn agent_card<J: Js>(js: J, agent: &J::Value, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let url = js.new_instance("URL", &[js.get(options, "url")?])?;
    let checks = js.record(&[("requireHttps", js.get(options, "requireHttps")?)])?;
    let url = super::surface::endpoint_url(js, url, &checks, js.string("interface"))?;
    let facts = js.record(&[
        ("id", js.get(agent, "id")?),
        ("name", js.get(agent, "name")?),
        ("description", js.get(agent, "description")?),
    ])?;
    let settings = js.object()?;
    for key in [
        "securitySchemes",
        "securityRequirements",
        "tags",
        "examples",
        "protocolBinding",
        "version",
        "documentationUrl",
        "iconUrl",
    ] {
        js.set(&settings, key, &js.get(options, key)?)?;
    }
    js.set(&settings, "url", &js.get(&url, "href")?)?;
    js.set(&settings, "provider", &js.undefined())?;
    let card = call_mapped(js, "agentCard", &[facts, settings], "A2A security ")?;
    let version = js.get(hooks, "A2A_PROTOCOL_VERSION")?;
    for binding in js.elements(&js.get(&card, "supportedInterfaces")?)? {
        js.set(&binding, "protocolVersion", &version)?;
    }
    js.set(&card, "provider", &js.get(options, "provider")?)?;
    Ok(card)
}

fn create_server<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let card = js.get(options, "agentCard")?;
    let security = [
        js.get(&card, "securitySchemes")?,
        js.get(&card, "securityRequirements")?,
    ];
    call_mapped(js, "security", &security, "A2A security ")?;
    let mut store = js.get(options, "taskStore")?;
    if js.nullish(&store) {
        store = js.construct(&js.get(hooks, "InMemoryTaskStore")?, &[])?;
    }
    let executor = js.construct(
        &js.get(hooks, "DefinedAgentA2AExecutor")?,
        std::slice::from_ref(options),
    )?;
    let handler = js.construct(
        &js.get(hooks, "DefaultRequestHandler")?,
        &[card.clone(), store.clone(), executor.clone()],
    )?;
    js.record(&[
        ("agentCard", card),
        ("executor", executor),
        ("taskStore", store),
        ("requestHandler", handler),
    ])
}
