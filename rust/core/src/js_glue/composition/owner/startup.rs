use super::Owner;
use crate::js_glue::{
    Js, JsResult,
    promise::{Scope, promise},
};

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = js.get(args, "0")?;
    let host = js.get(args, "1")?;
    let hooks = js.get(args, "2")?;
    let owner = Owner {
        js,
        state: js.record(&[("hooks", hooks)])?,
    };
    promise(js, |scope| async move { start(owner, input, host, &scope).await })
}

async fn start<J: Js>(owner: Owner<J>, input: J::Value, host: J::Value, scope: &Scope<J>) -> JsResult<J> {
    let js = owner.js;
    let platform = owner.hook("createRuntimePlatform", &[host])?;
    let options = owner.hook("captureRuntimeOwnerOptions", &[input])?;
    let config = js.get(&options, "observability")?;
    let signal = js.get(&options, "signal")?;
    let plan = owner.hook(
        "preflightRuntimeCapabilities",
        &[
            js.get(&options, "providers")?,
            js.get(&config, "exporters")?,
            js.get(&options, "defaultProvider")?,
            signal.clone(),
        ],
    )?;
    let resources = owner.construct("RuntimeResources", std::slice::from_ref(&platform))?;
    let mut observation = js.undefined();
    let result = start_preflighted(
        Startup {
            owner: &owner,
            plan: &plan,
            options: &options,
            config: &config,
            resources: &resources,
            platform,
            signal,
        },
        &mut observation,
        scope,
    )
    .await;
    if result.is_err() {
        js.opt_call(&observation, "seal", &[])?;
        js.call(&resources, "close", &[])?;
    }
    result
}

struct Startup<'a, J: Js> {
    owner: &'a Owner<J>,
    plan: &'a J::Value,
    options: &'a J::Value,
    config: &'a J::Value,
    resources: &'a J::Value,
    platform: J::Value,
    signal: J::Value,
}

async fn start_preflighted<J: Js>(start: Startup<'_, J>, observation: &mut J::Value, scope: &Scope<J>) -> JsResult<J> {
    let (resource, registry) = startup_resources(&start, observation)?;
    let Startup {
        owner,
        options,
        signal,
        plan,
        platform,
        resources,
        ..
    } = start;
    let js = owner.js;
    let logger = js.call(
        observation,
        "logger",
        &[js.record(&[("scope", js.string("sdk.provider.setup"))])?],
    )?;
    let dependencies = js.record(&[
        ("registry", registry.clone()),
        ("logger", logger),
        ("resources", resources.clone()),
    ])?;
    let deadlines = js.record(&[
        ("startupTimeoutMs", js.get(options, "startupTimeoutMs")?),
        ("rollbackTimeoutMs", js.get(options, "closeTimeoutMs")?),
    ])?;
    optional(js, &deadlines, "signal", signal)?;
    let pending = owner.hook("activateRuntimeCapabilities", &[plan.clone(), dependencies, deadlines])?;
    let capabilities = scope.wait_result(Ok(pending)).await?;
    let operations = owner.construct("RuntimeOperations", std::slice::from_ref(resources))?;
    let selection = js.get(plan, "selection")?;
    let topology = owner.hook("providerTopology", std::slice::from_ref(&selection))?;
    let input = js.record(&[
        ("codeMode", js.get(options, "experimentalCodeMode")?),
        ("registry", registry),
        ("operations", operations),
        ("platform", platform),
        ("resources", resources.clone()),
        ("observation", observation.clone()),
        ("resource", resource),
        ("topology", topology),
        ("selection", selection),
        ("providersOwned", js.get(&capabilities, "providers")?),
        ("exporters", js.get(&capabilities, "exporters")?),
        ("closeTimeoutMs", js.get(options, "closeTimeoutMs")?),
        ("embeddingRegistry", js.get(&capabilities, "embeddingRegistry")?),
    ])?;
    owner.construct("RuntimeCompositionOwner", &[input])
}

fn startup_resources<J: Js>(start: &Startup<'_, J>, observation: &mut J::Value) -> JsResult<J, (J::Value, J::Value)> {
    let Startup {
        owner,
        options,
        config,
        plan,
        platform,
        resources,
        ..
    } = start;
    let js = owner.js;
    let resource = owner.hook(
        "createRuntimeResource",
        &[js.get(options, "resource")?, platform.clone()],
    )?;
    let runtime = js.record(&[("platform", platform.clone()), ("resources", (*resources).clone())])?;
    *observation = owner.construct(
        "RuntimeObservationPort",
        &[
            resource.clone(),
            js.get(plan, "exporters")?,
            runtime,
            observation_options(js, options, config)?,
        ],
    )?;
    let registry_options = js.record(&[
        ("observation", observation.clone()),
        ("observationResource", resource.clone()),
    ])?;
    optional(js, &registry_options, "defaults", js.get(options, "defaults")?)?;
    let registry = owner.construct("ModelRegistry", &[registry_options])?;
    Ok((resource, registry))
}

fn observation_options<J: Js>(js: J, options: &J::Value, config: &J::Value) -> JsResult<J> {
    let result = js.object()?;
    for (key, source) in [
        ("mode", "mode"),
        ("content", "content"),
        ("minimumLogLevel", "minimumLogLevel"),
        ("processors", "processors"),
        ("redactors", "redactors"),
        ("includeErrorStacks", "includeErrorStacks"),
        ("openSpan", "openSpan"),
        ("maxEvents", "maxQueueEvents"),
        ("maxBytes", "maxQueueBytes"),
        ("maxBatchEvents", "maxBatchEvents"),
        ("maxBatchBytes", "maxBatchBytes"),
        ("flushTimeoutMs", "flushTimeoutMs"),
        ("shutdownTimeoutMs", "shutdownTimeoutMs"),
    ] {
        optional(js, &result, key, js.get(config, source)?)?;
    }
    for key in ["diagnosticMaxEvents", "diagnosticMaxBytes"] {
        optional(js, &result, key, js.get(options, key)?)?;
    }
    Ok(result)
}

fn optional<J: Js>(js: J, target: &J::Value, key: &str, value: J::Value) -> JsResult<J, ()> {
    if !js.is_undefined(&value) {
        js.set(target, key, &value)?;
    }
    Ok(())
}
