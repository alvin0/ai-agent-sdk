use super::{Js, JsResult};
use crate::node::auth_oauth_environment::{
    ANTIGRAVITY_CLIENT_ID_ENV, ANTIGRAVITY_CLIENT_SECRET_ENV, should_check_client_match, use_environment_secret,
};

pub(super) fn apply<J: Js>(js: J, options: J::Value, env: &J::Value) -> JsResult<J> {
    let client_id = js.get(&options, "clientId")?;
    let client_id = or_env(js, env, client_id, ANTIGRAVITY_CLIENT_ID_ENV)?;
    let explicit_secret = js.get(&options, "clientSecret")?;
    let client_secret = if js.nullish(&explicit_secret) {
        environment_secret(js, &options, env)?
    } else {
        explicit_secret
    };
    let result = js.object()?;
    js.spread(&result, options)?;
    for (key, value) in [("clientId", client_id), ("clientSecret", client_secret)] {
        if !js.is_undefined(&value) && !js.equal(&value, &js.string("")) {
            js.set(&result, key, &value)?;
        }
    }
    Ok(result)
}

fn or_env<J: Js>(js: J, env: &J::Value, explicit: J::Value, key: &str) -> JsResult<J> {
    if js.nullish(&explicit) {
        js.opt_call(&js.get(env, key)?, "trim", &[])
    } else {
        Ok(explicit)
    }
}

fn environment_secret<J: Js>(js: J, options: &J::Value, env: &J::Value) -> JsResult<J> {
    let environment_id = or_env(js, env, js.undefined(), ANTIGRAVITY_CLIENT_ID_ENV)?;
    let explicit = js.get(options, "clientId")?;
    let check = should_check_client_match(!js.is_undefined(&explicit), !js.is_undefined(&environment_id));
    let same = check && js.equal(&js.get(options, "clientId")?, &environment_id);
    if use_environment_secret(check, same) {
        or_env(js, env, js.undefined(), ANTIGRAVITY_CLIENT_SECRET_ENV)
    } else {
        Ok(js.undefined())
    }
}
