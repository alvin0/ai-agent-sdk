//! Authorization outcomes of a failed MCP connect or tool call: OAuth retention, generation
//! teardown, state publication and the authenticate operation's evidence.

use super::surface::{begin_attempt, error_code, error_of, settle};
use super::{Js, JsResult, policy};
use crate::js_glue::promise::promise;

pub(super) fn authentication_failed<J: Js>(js: J, hooks: &J::Value, host: &J::Value, error: J::Value) -> JsResult<J> {
    let handles = begin_attempt(js, hooks, authenticate(js, host)?)?;
    let code = error_code(js, hooks, error)?;
    settle(js, &handles, "fail", &[code])?;
    Ok(js.undefined())
}

pub(super) fn is_instance_of<J: Js>(js: J, hooks: &J::Value, class: &str, error: &J::Value) -> JsResult<J, bool> {
    let result = js.call(&js.get(hooks, class)?, "isInstance", std::slice::from_ref(error))?;
    Ok(js.truthy(&result))
}

pub(super) fn connect_authorization<J: Js>(
    js: J,
    hooks: J::Value,
    [host, generation, transport, context]: [J::Value; 4],
) -> JsResult<J> {
    promise(js, move |scope| async move {
        let error = js.get(&context, "error")?;
        if !is_instance_of(js, &hooks, "UnauthorizedError", &error)? {
            return Ok(js.undefined());
        }
        let failure = js.get(&context, "failure")?;
        let applied = apply_unauthorized(
            js,
            hooks.clone(),
            [host.clone(), generation, transport, failure.clone(), js.undefined()],
        );
        scope.wait_result(applied).await?;
        js.call(
            &js.get(&context, "operation")?,
            "fail",
            &[error_code(js, &hooks, error.clone())?],
        )?;
        authentication_failed(js, &hooks, &host, error)?;
        Err(js.throw(failure))
    })
}

pub(super) fn tool_authorization<J: Js>(
    js: J,
    hooks: J::Value,
    [host, generation, error]: [J::Value; 3],
) -> JsResult<J> {
    promise(js, move |scope| async move {
        if is_instance_of(js, &hooks, "InsufficientScopeError", &error)? {
            let authorization = js.record(&[
                ("kind", js.get(&host, "authenticationKind")?),
                ("reason", js.string("insufficient-scope")),
            ])?;
            let scope_name = js.get(&error, "requiredScope")?;
            if !js.is_undefined(&scope_name) {
                js.define(&authorization, "requiredScope", &scope_name)?;
            }
            let details = js.record(&[("authorization", authorization)])?;
            with_protocol(js, &details, &host)?;
            let args = [
                js.string("scope-authorization-required"),
                js.get(&host, "reconnectAttempts")?,
                error_of(js, error)?,
                details,
            ];
            js.call(&host, "publish", &args)?;
        } else if is_instance_of(js, &hooks, "UnauthorizedError", &error)? {
            scope
                .wait_result(unauthorized_tool(js, hooks, [host, generation, error]))
                .await?;
        }
        Ok(js.undefined())
    })
}

pub(super) fn with_protocol<J: Js>(js: J, details: &J::Value, host: &J::Value) -> JsResult<J, ()> {
    let protocol = js.get(&js.get(host, "currentState")?, "protocol")?;
    if !js.is_undefined(&protocol) {
        js.set(details, "protocol", &protocol)?;
    }
    Ok(())
}

pub(super) fn unauthorized_tool<J: Js>(
    js: J,
    hooks: J::Value,
    [host, generation, error]: [J::Value; 3],
) -> JsResult<J> {
    let transport = js.get(&generation, "transport")?;
    if js.equal(&js.get(&host, "current")?, &generation) {
        js.set(&host, "current", &js.undefined())?;
    }
    let protocol = js.get(&js.get(&host, "currentState")?, "protocol")?;
    apply_unauthorized(js, hooks, [host, generation, transport, error_of(js, error)?, protocol])
}

pub(super) fn apply_unauthorized<J: Js>(js: J, hooks: J::Value, values: [J::Value; 5]) -> JsResult<J> {
    promise(js, move |scope| async move {
        let [host, generation, transport, error, protocol] = values;
        let capable = ["StreamableHTTPClientTransport", "SSEClientTransport"]
            .iter()
            .try_fold(false, |found, class| -> JsResult<J, bool> {
                Ok(found || js.is_instance(&transport, &js.get(&hooks, class)?)?)
            })?;
        let facts = js.record(&[
            ("kind", js.get(&host, "authenticationKind")?),
            ("capable", js.boolean(capable)),
        ])?;
        let decision = policy(js, "unauthorized", facts)?;
        if js.truthy(&js.get(&decision, "retain")?) {
            let pending = js.record(&[("client", generation), ("transport", transport)])?;
            js.set(&host, "pendingAuthorization", &pending)?;
        } else {
            scope
                .wait_result(js.call(&host, "closeGeneration", &[generation]))
                .await?;
        }
        let details = js.record(&[("authorization", js.get(&decision, "authorization")?)])?;
        if !js.is_undefined(&protocol) {
            js.define(&details, "protocol", &protocol)?;
        }
        let args = [
            js.get(&decision, "status")?,
            js.get(&host, "reconnectAttempts")?,
            error,
            details,
        ];
        js.call(&host, "publish", &args)?;
        Ok(js.undefined())
    })
}

pub(super) fn authenticate<J: Js>(js: J, host: &J::Value) -> JsResult<J, [J::Value; 3]> {
    let logger = js.get(&js.get(host, "options")?, "logger")?;
    Ok([logger, js.get(host, "integrationFamily")?, js.string("authenticate")])
}
