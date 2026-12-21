//! Node path facts, the host process table, and confined-execution teardown.

use super::{Js, JsResult, freeze, node_facades::policy};
use crate::js_glue::{
    Type,
    callback::callback_with,
    promise::{Deferred, Scope, promise},
};
use std::slice::from_ref;

/// Credential stores under the home directory, as path segments.
const HOME_SECRETS: [&[&str]; 10] = [
    &[".ssh"],
    &[".aws"],
    &[".gnupg"],
    &[".kube"],
    &[".docker"],
    &[".config", "gh"],
    &[".config", "gcloud"],
    &[".npmrc"],
    &[".netrc"],
    &[".git-credentials"],
];

/// Host daemon sockets: connecting to one is not a file write.
const HOST_SOCKETS: [&str; 6] = [
    "/var/run/docker.sock",
    "/run/docker.sock",
    "/var/run/podman/podman.sock",
    "/run/podman/podman.sock",
    "/run/containerd/containerd.sock",
    "/var/run/dbus",
];

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let arg = |index| js.get(args, index);
    match method {
        "nodePathResolver" => resolver(js, hooks),
        "nodeTempRoots" => {
            let root = js.call(hooks, "tmpdir", &[])?;
            let root = js.call(hooks, "normalizePath", &[root])?;
            freeze(js, js.array(&[root])?)
        }
        "nodeIsDirectory" => {
            let (hooks, path) = (hooks.clone(), arg("0")?);
            promise(js, |scope| async move {
                let stats = scope.wait_result(js.call(&hooks, "stat", &[path])).await;
                Ok(stats
                    .and_then(|stats| js.call(&stats, "isDirectory", &[]))
                    .unwrap_or_else(|_| js.boolean(false)))
            })
        }
        "nodeHardenedPaths" => hardened(js, hooks, arg("0")?),
        "nodeDescendants" => {
            let platform = platform_or_host(js, hooks, arg("1")?)?;
            descendants(js, hooks, arg("0")?, platform)
        }
        _ => terminate(js, hooks.clone(), arg("0")?, arg("1")?),
    }
}

fn argument<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

/// The running platform stands in for an omitted one.
pub(super) fn platform_or_host<J: Js>(js: J, hooks: &J::Value, platform: J::Value) -> JsResult<J> {
    if js.is_undefined(&platform) {
        js.get(&js.get(hooks, "process")?, "platform")
    } else {
        Ok(platform)
    }
}

/// Whether a child has already exited, judged as `exitCode !== null || signalCode !== null`.
pub(super) fn exited<J: Js>(js: J, child: &J::Value) -> JsResult<J, bool> {
    Ok(
        js.type_of(&js.get(child, "exitCode")?) != Type::Null
            || js.type_of(&js.get(child, "signalCode")?) != Type::Null,
    )
}

fn resolver<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let realpath = callback_with(js, hooks, |js, hooks, args| {
        let path = argument(js, args, 0);
        promise(js, |scope| async move { real(js, &scope, &hooks, path).await })
    })?;
    let exists = callback_with(js, hooks, |js, hooks, args| {
        let path = argument(js, args, 0);
        promise(js, |scope| async move {
            // `lstat`, not `stat`: a dangling symbolic link still exists.
            let found = scope.wait_result(js.call(&hooks, "lstat", &[path])).await;
            Ok(js.boolean(found.is_ok()))
        })
    })?;
    let read_link = callback_with(js, hooks, |js, hooks, args| {
        let path = argument(js, args, 0);
        promise(js, |scope| async move {
            let target = link_target(js, &scope, &hooks, path).await;
            Ok(target.unwrap_or_else(|_| js.undefined()))
        })
    })?;
    let links = callback_with(js, hooks, |js, hooks, args| {
        let path = argument(js, args, 0);
        promise(js, |scope| async move {
            let count = scope
                .wait_result(js.call(&hooks, "stat", &[path]))
                .await
                .and_then(|stats| js.get(&stats, "nlink"));
            Ok(count.unwrap_or_else(|_| js.number(1.0)))
        })
    })?;
    let resolver = js.record(&[
        ("realpath", realpath),
        ("exists", exists),
        ("readLink", read_link),
        ("hardLinkCount", links),
    ])?;
    freeze(js, resolver)
}

/// A symbolic link's target; `undefined` for anything else.
async fn link_target<J: Js>(js: J, scope: &Scope<J>, hooks: &J::Value, path: J::Value) -> JsResult<J> {
    let stats = scope.wait_result(js.call(hooks, "lstat", from_ref(&path))).await?;
    if js.truthy(&js.call(&stats, "isSymbolicLink", &[])?) {
        scope.wait_result(js.call(hooks, "readlink", &[path])).await
    } else {
        Ok(js.undefined())
    }
}

/// Resolve the longest existing prefix, then append the missing tail unchanged.
async fn real<J: Js>(js: J, scope: &Scope<J>, hooks: &J::Value, path: J::Value) -> JsResult<J> {
    let mut current = path.clone();
    let mut missing = Vec::new();
    loop {
        let resolved: JsResult<J> = async {
            let existing = scope
                .wait_result(js.call(hooks, "realpath", from_ref(&current)))
                .await?;
            missing.reverse();
            let mut parts = vec![existing];
            parts.extend(missing.iter().cloned());
            let joined = js.call(hooks, "join", &parts)?;
            js.call(hooks, "normalizePath", &[joined])
        }
        .await;
        if resolved.is_ok() {
            return resolved;
        }
        let parent = js.call(hooks, "dirname", from_ref(&current))?;
        if js.equal(&parent, &current) {
            return js.call(hooks, "normalizePath", &[path]);
        }
        missing.push(js.call(hooks, "basename", from_ref(&current))?);
        current = parent;
    }
}

fn hardened<J: Js>(js: J, hooks: &J::Value, env: J::Value) -> JsResult<J> {
    let env = if js.is_undefined(&env) {
        js.get(&js.get(hooks, "process")?, "env")?
    } else {
        env
    };
    let home = js.call(hooks, "homedir", &[])?;
    let mut paths = Vec::new();
    for segments in HOME_SECRETS {
        let mut parts = vec![home.clone()];
        parts.extend(segments.iter().map(|segment| js.string(segment)));
        paths.push(js.call(hooks, "join", &parts)?);
    }
    paths.extend(HOST_SOCKETS.iter().map(|path| js.string(path)));
    let agent = js.get(&env, "SSH_AUTH_SOCK")?;
    if !js.is_undefined(&agent) && !js.equal(&agent, &js.string("")) {
        paths.push(agent);
    }
    let docker = js.text(&js.get(&env, "DOCKER_HOST")?);
    if let Some(socket) = docker.as_deref().and_then(|host| host.strip_prefix("unix://")) {
        paths.push(js.string(socket));
    }
    let normalized = paths
        .into_iter()
        .map(|path| js.call(hooks, "normalizePath", &[path]))
        .collect::<Result<Vec<_>, _>>()?;
    freeze(js, js.array(&normalized)?)
}

/// The `ps` listing the policy asks for, or `undefined` where it cannot be read.
pub(super) fn process_table<J: Js>(js: J, hooks: &J::Value, [platform, root, sample]: [J::Value; 3]) -> JsResult<J> {
    if !js.truthy(&policy(js, "node.processTable", vec![platform, root, sample.clone()])?) {
        return Ok(js.undefined());
    }
    let columns = if js.truthy(&sample) {
        "pid=,ppid=,pgid=,rss=,time="
    } else {
        "pid=,ppid=,pgid="
    };
    let listing = || -> JsResult<J> {
        let args = js.array(&[js.string("-A"), js.string("-o"), js.string(columns)])?;
        let options = js.record(&[
            ("encoding", js.string("utf8")),
            ("timeout", js.number(5000.0)),
            ("windowsHide", js.boolean(true)),
        ])?;
        let listing = js.call(hooks, "spawnSync", &[js.string("ps"), args, options])?;
        if js.numeric(&js.get(&listing, "status")?) != Some(0.0) {
            return Ok(js.undefined());
        }
        let stdout = js.get(&listing, "stdout")?;
        Ok(if js.nullish(&stdout) { js.string("") } else { stdout })
    };
    Ok(listing().unwrap_or_else(|_| js.undefined()))
}

pub(super) fn descendants<J: Js>(js: J, hooks: &J::Value, root: J::Value, platform: J::Value) -> JsResult<J> {
    let table = process_table(js, hooks, [platform, root.clone(), js.boolean(false)])?;
    freeze(js, policy(js, "node.descendants", vec![table, root])?)
}

pub(super) fn terminate<J: Js>(js: J, hooks: J::Value, child: J::Value, options: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let options = if js.is_undefined(&options) {
            js.object()?
        } else {
            options
        };
        let process = js.get(&hooks, "process")?;
        let platform = js.get(&options, "platform")?;
        let platform = if js.nullish(&platform) {
            js.get(&process, "platform")?
        } else {
            platform
        };
        let pid = js.get(&child, "pid")?;
        if js.is_undefined(&pid) {
            let signalled = freeze(js, js.array(&[])?)?;
            return freeze(
                js,
                js.record(&[("signalled", signalled), ("strays", js.boolean(false))])?,
            );
        }
        let plan = policy(js, "node.teardown", vec![options, platform.clone()])?;
        let sweep = js.truthy(&js.get(&plan, "sweep")?);
        let survey = |platform: &J::Value| {
            if sweep {
                descendants(js, &hooks, pid.clone(), platform.clone())
            } else {
                js.array(&[])
            }
        };
        let before = survey(&platform)?;
        signal_group(js, &process, &pid, "SIGTERM");
        scope.wait_result(settle(js, &child, js.get(&plan, "grace")?)).await?;
        signal_group(js, &process, &pid, "SIGKILL");
        let report = policy(js, "node.teardownReport", vec![pid.clone(), before, survey(&platform)?])?;
        let signalled = js.get(&report, "signalled")?;
        for stray in js.elements(&signalled)?.into_iter().skip(1) {
            // Already gone is the outcome a teardown wants.
            let _ = js.call(&process, "kill", &[stray, js.string("SIGKILL")]);
        }
        freeze(js, signalled)?;
        freeze(js, report)
    })
}

/// Signal the whole process group, falling back to the process alone.
fn signal_group<J: Js>(js: J, process: &J::Value, pid: &J::Value, signal: &str) {
    let group = js.number(-js.numeric(pid).unwrap_or_default());
    if js.call(process, "kill", &[group, js.string(signal)]).is_ok() {
        return;
    }
    let _ = js.call(process, "kill", &[pid.clone(), js.string(signal)]);
}

/// Resolve once the process exits, or once the grace period is over.
fn settle<J: Js>(js: J, child: &J::Value, grace: J::Value) -> JsResult<J> {
    let Deferred { promise, resolve, .. } = Deferred::new(js)?;
    if exited(js, child)? {
        js.invoke(&resolve, &js.undefined(), &[])?;
        return Ok(promise);
    }
    let state = js.record(&[("child", child.clone()), ("resolve", resolve)])?;
    let done = callback_with(js, &state, |js, state, _| {
        js.global_call("clearTimeout", &[js.get(&state, "timer")?])?;
        js.invoke(&js.get(&state, "resolve")?, &js.undefined(), &[])
    })?;
    js.set(&state, "done", &done)?;
    let expire = callback_with(js, &state, |js, state, _| {
        js.call(
            &js.get(&state, "child")?,
            "off",
            &[js.string("exit"), js.get(&state, "done")?],
        )?;
        js.invoke(&js.get(&state, "resolve")?, &js.undefined(), &[])
    })?;
    let timer = js.global_call("setTimeout", &[expire, grace])?;
    js.set(&state, "timer", &timer)?;
    js.call(child, "once", &[js.string("exit"), done])?;
    Ok(promise)
}
