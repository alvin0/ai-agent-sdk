use super::{Js, JsResult};
use crate::{
    js_glue::{
        callback::call_value,
        promise::{Scope, promise},
    },
    sandbox::node::{bwrap, local, profile},
};
use std::{cell::RefCell, rc::Rc, slice::from_ref};

struct Local<J: Js> {
    js: J,
    hooks: J::Value,
    options: J::Value,
    platform: J::Value,
    roots: J::Value,
    resolver: J::Value,
    probe: bool,
    timeout: J::Value,
    selected: RefCell<Option<J::Value>>,
}

pub(super) fn open<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let platform = default(js, js.get(&options, "platform")?, || js.get(&hooks, "platform"))?;
    let temp_roots = default(js, js.get(&options, "tempRoots")?, || js.array(&[]))?;
    let resolver = default(js, js.get(&options, "resolver")?, || {
        js.call(&hooks, "nodePathResolver", &[])
    })?;
    let roots = js.record(&[("tempRoots", temp_roots)])?;
    if !js.equal(&js.get(&options, "hardenDefaults")?, &js.boolean(false)) {
        js.define(&roots, "deniedPaths", &js.call(&hooks, "hardenedDeniedPaths", &[])?)?;
    }
    if !js.is_undefined(&js.get(&options, "allowAliasedWrites")?) {
        js.define(&roots, "allowAliasedWrites", &js.get(&options, "allowAliasedWrites")?)?;
    }
    let roots = freeze(js, roots)?;
    let probe = js.get(&options, "probe")?;
    let timeout = default(js, js.get(&options, "probeTimeoutMs")?, || Ok(js.number(5_000.0)))?;
    let provider = Rc::new(Local {
        js,
        hooks,
        options,
        platform,
        roots,
        resolver,
        probe: js.nullish(&probe) || js.truthy(&probe),
        timeout,
        selected: RefCell::default(),
    });
    let fence = {
        let provider = Rc::clone(&provider);
        js.function(move |[policy, _, _]| {
            provider.call(
                "createFsFence",
                &[policy, provider.resolver.clone(), provider.roots.clone()],
            )
        })?
    };
    let confine = js.function(move |[argv, policy, _]| {
        let provider = Rc::clone(&provider);
        promise(js, |scope| async move { provider.confine(&scope, argv, policy).await })
    })?;
    freeze(
        js,
        js.record(&[("id", js.string("local")), ("fence", fence), ("confine", confine)])?,
    )
}

impl<J: Js> Local<J> {
    fn call(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.hooks, name)?, &js.undefined(), args)
    }

    fn unavailable(&self, attempted: J::Value, detail: J::Value) -> JsResult<J, J::Error> {
        let js = self.js;
        let ctor = js.get(&self.hooks, "SandboxUnavailableError")?;
        Ok(js.throw(js.construct(&ctor, &[self.platform.clone(), attempted, detail])?))
    }

    fn required(&self, reached: &str, runner: J::Value, execution: bool) -> JsResult<J, ()> {
        let js = self.js;
        let required = js
            .text(&js.get(&self.options, "requireEnforcement")?)
            .unwrap_or_default();
        if let Some(detail) = local::enforcement_detail(reached, &required, execution) {
            return Err(self.unavailable(js.array(&[runner])?, js.string(&detail))?);
        }
        Ok(())
    }

    fn select(&self, workspace: J::Value) -> JsResult<J> {
        let js = self.js;
        let previous = self.selected.borrow().clone();
        let selected = if let Some(selected) = previous {
            selected
        } else {
            let chain = self.call("platformChain", from_ref(&self.platform))?;
            let selected = self.choose(&chain, &workspace)?;
            self.selected.replace(Some(selected.clone()));
            selected
        };
        if js.is_undefined(&selected) {
            let chain = self.call("platformChain", from_ref(&self.platform))?;
            let detail = if js.equal(&self.platform, &js.string("win32")) {
                js.string(crate::sandbox::node::WINDOWS_UNAVAILABLE_REASON)
            } else {
                js.undefined()
            };
            return Err(self.unavailable(chain, detail)?);
        }
        if !js.is_undefined(&js.get(&self.options, "requireEnforcement")?) {
            let descriptor = self.call("runnerDescriptor", from_ref(&selected))?;
            self.required(&text(js, &descriptor, "enforcement")?, selected.clone(), false)?;
        }
        Ok(selected)
    }

    fn choose(&self, chain: &J::Value, workspace: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !self.probe {
            return js.get(chain, "0");
        }
        for runner in js.elements(chain)? {
            let available = self.call(
                "probeRunner",
                &[runner.clone(), workspace.clone(), self.timeout.clone()],
            )?;
            if js.truthy(&available) {
                return Ok(runner);
            }
        }
        Ok(js.undefined())
    }

    async fn confine(&self, scope: &Scope<J>, argv: J::Value, policy: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.numeric(&js.get(&argv, "length")?) == Some(0.0) {
            return Err(js.error("TypeError", "confine requires a non-empty argv"));
        }
        if js.equal(&js.get(&policy, "baseline")?, &js.string("deny")) {
            return Err(self.unavailable(js.array(&[])?, js.string(local::DENY_BASELINE))?);
        }
        let command = js.get(&self.options, "runnerCommand")?;
        if !js.is_undefined(&command)
            && js
                .numeric(&js.get(&command, "length")?)
                .is_some_and(|length| length > 0.0)
        {
            self.custom(scope, (argv, command), policy).await
        } else {
            self.standard(scope, argv, policy).await
        }
    }

    async fn aliases(&self, scope: &Scope<J>, policy: &J::Value) -> JsResult<J, (bool, J::Value)> {
        let js = self.js;
        let skip = js.equal(&js.get(&self.options, "maskAliasedInodes")?, &js.boolean(false))
            || js.equal(&js.get(&self.options, "allowAliasedWrites")?, &js.boolean(true));
        if skip {
            scope.checkpoint().await?;
            return Ok((true, js.array(&[])?));
        }
        let roots = self.call("writableRoots", &[policy.clone(), self.roots.clone()])?;
        let scan = call_value(js, scope, "sandbox.local.aliases", || {
            self.call(
                "findAliasedPaths",
                &[js.get(&roots, "roots")?, js.get(&self.options, "aliasScanOptions")?],
            )
        })
        .await?;
        Ok((js.truthy(&js.get(&scan, "complete")?), js.get(&scan, "aliased")?))
    }

    async fn profile(&self, scope: &Scope<J>, policy: &J::Value, (backend, aliases): (&str, J::Value)) -> JsResult<J> {
        let js = self.js;
        let mut args = vec![policy.clone(), self.roots.clone()];
        let operation = if backend == "seatbelt" {
            "seatbeltProfileArgs"
        } else {
            let variant = if backend == "bwrap-restricted" {
                "restricted"
            } else {
                "full"
            };
            args.push(js.string(variant));
            "bwrapProfileArgs"
        };
        args.push(aliases);
        call_value(js, scope, "sandbox.local.profile", || self.call(operation, &args)).await
    }
}

struct ResultProfile<V> {
    backend: V,
    enforcement: String,
    program: V,
    profile: V,
    separator: V,
    denial: V,
    failure: V,
    seatbelt: bool,
}

impl<J: Js> Local<J> {
    async fn custom(&self, scope: &Scope<J>, (argv, command): (J::Value, J::Value), policy: J::Value) -> JsResult<J> {
        let js = self.js;
        let (complete, aliases) = self.aliases(scope, &policy).await?;
        let enforcement = local::enforcement(complete, "full");
        let backend = js.string("custom");
        self.required(enforcement, backend.clone(), true)?;
        let profile = self.profile(scope, &policy, ("custom", aliases)).await?;
        let fatal = default(js, js.get(&self.options, "runnerFailureSignatures")?, || js.array(&[]))?;
        let failure = freeze(js, js.record(&[("fatalSignatures", fatal)])?)?;
        self.finish(
            ResultProfile {
                backend,
                enforcement: enforcement.into(),
                program: command,
                profile,
                separator: js.array(&[js.string("--")])?,
                denial: js.get(&self.hooks, "BWRAP_DENIAL_SIGNATURES")?,
                failure: freeze(js, js.array(&[failure])?)?,
                seatbelt: false,
            },
            &policy,
            &argv,
        )
    }

    async fn standard(&self, scope: &Scope<J>, argv: J::Value, policy: J::Value) -> JsResult<J> {
        let js = self.js;
        let runner = self.select(js.get(&policy, "workspaceRoot")?)?;
        let descriptor = self.call("runnerDescriptor", from_ref(&runner))?;
        let backend = js.text(&runner).unwrap_or_default();
        let (complete, aliases) = self.aliases(scope, &policy).await?;
        let profile = self.profile(scope, &policy, (&backend, aliases)).await?;
        let seatbelt = backend == "seatbelt";
        let validated = seatbelt && self.validated(&profile)?;
        let reached = text(js, &descriptor, "enforcement")?;
        let enforcement = local::enforcement(complete, &reached);
        let id = js.get(&descriptor, "id")?;
        self.required(enforcement, id.clone(), true)?;
        let failure = if validated {
            js.get(&self.hooks, "SEATBELT_VALIDATED_FAILURE_RULES")?
        } else {
            js.get(&descriptor, "runnerFailureRules")?
        };
        self.finish(
            ResultProfile {
                backend: id,
                enforcement: enforcement.into(),
                profile,
                seatbelt,
                failure,
                program: js.array(&[js.get(&descriptor, "program")?])?,
                separator: js.get(&descriptor, "separator")?,
                denial: js.get(&descriptor, "denialSignatures")?,
            },
            &policy,
            &argv,
        )
    }

    fn validated(&self, profile: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let text = js.get(profile, "1")?;
        Ok(!js.is_undefined(&text) && js.truthy(&self.call("seatbeltProfileAccepted", &[text])?))
    }

    fn finish(&self, result: ResultProfile<J::Value>, policy: &J::Value, argv: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut all = js.elements(&result.program)?;
        for part in [&result.profile, &result.separator, argv] {
            all.extend(js.elements(part)?);
        }
        let argv = freeze(js, js.array(&all)?)?;
        let env = self.call("sandboxEnv", &[result.backend.clone(), js.get(policy, "mode")?])?;
        let network = default(js, js.get(policy, "network")?, || Ok(js.string("allow-all")))?;
        let network = profile::network_enforcement(&js.text(&network).unwrap_or_default());
        let output = js.record(&[
            ("argv", argv),
            ("enforcement", js.string(&result.enforcement)),
            ("backend", result.backend),
            ("denialSignatures", result.denial),
            ("runnerFailureRules", result.failure),
            ("env", env),
            ("networkEnforcement", js.string(network)),
        ])?;
        if !result.seatbelt {
            js.define(&output, "statusFd", &js.number(f64::from(bwrap::STATUS_FD)))?;
        }
        freeze(js, output)
    }
}

fn default<J: Js>(js: J, value: J::Value, fallback: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    if js.nullish(&value) { fallback() } else { Ok(value) }
}

fn text<J: Js>(js: J, value: &J::Value, key: &str) -> JsResult<J, String> {
    Ok(js.text(&js.get(value, key)?).unwrap_or_default())
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}
