//! Lower both sides of the QuickJS boundary from a common method schema.
//! Queueing, blocking, CPU accounting and the guest job pump remain hand-written.
use super::{Module, quote};

enum Mode {
    Blocking,
    Queued,
}
enum Field {
    Text,
    Arguments,
    Retain,
}
struct Method {
    binding: &'static str,
    name: &'static str,
    packet: &'static str,
    fields: &'static [(&'static str, Field)],
    project_value: bool,
}
const METHODS: &[Method] = &[
    Method {
        binding: "callTool",
        name: "callToolResult",
        packet: "call",
        fields: &[
            ("tool", Field::Text),
            ("args", Field::Arguments),
            ("retain", Field::Retain),
        ],
        project_value: false,
    },
    Method {
        binding: "loadResult",
        name: "loadResult",
        packet: "load",
        fields: &[("handle", Field::Text)],
        project_value: true,
    },
];
const REQUIRED: &[&str] = &[
    "cpuMs",
    "heapBytes",
    "maxReplyBytes",
    "maxProjectionBytes",
    "maxSourceBytes",
];
const STACK_BYTES: usize = 256 * 1024;

pub(super) fn blocking(m: &mut Module) {
    emit(m, Mode::Blocking)
}
pub(super) fn queued(m: &mut Module) {
    emit(m, Mode::Queued)
}

impl Method {
    fn host(&self, m: &mut Module) {
        let name = self.binding;
        let parameters = self.fields.iter().map(|(key, _)| *key).collect::<Vec<_>>().join(", ");
        m.line(&format!(
            "const {name} = vm.newFunction('__{name}', ({parameters}) => {{"
        ));
        let mut members = vec![format!("type: {}", quote(self.packet))];
        for (key, kind) in self.fields {
            let read = match kind {
                Field::Text => format!("vm.getString({key})"),
                Field::Retain => format!("vm.dump({key}) === true"),
                Field::Arguments => {
                    m.line(&format!("  const encoded = vm.getString({key})"));
                    m.line("  if (Buffer.byteLength(encoded) > limits.maxReplyBytes) throw new Error('PROGRAM_INVALID_ARGUMENTS')");
                    "JSON.parse(encoded)".into()
                }
            };
            m.line(&format!("  const _{key} = {read}"));
            members.push(format!("{key}: _{key}"));
        }
        m.line(&format!("  return port.send({{ {} }})", members.join(", ")));
        m.line("})");
        install(m, name);
    }

    fn guest(&self, m: &mut Module, prefix: &str, wait: &str) {
        let mut params = vec![];
        let mut args = vec![];
        let mut encoders = vec![];
        for (key, kind) in self.fields {
            match kind {
                Field::Retain => {
                    params.push("options");
                    args.push(format!("!!(options && options.{key})"));
                }
                Field::Text => {
                    params.push(*key);
                    args.push(format!("String({key})"));
                }
                Field::Arguments => {
                    params.push(*key);
                    encoders.push(format!(
                        "  const _{key} = __encodeArguments({key} === undefined ? {{}} : {key});"
                    ));
                    args.push(format!("_{key}"));
                }
            }
        }
        m.line(&format!("{prefix}function {}({}) {{", self.name, params.join(", ")));
        for encoder in encoders {
            m.line(&encoder);
        }
        let suffix = if self.project_value { ".value" } else { "" };
        m.line(&format!(
            "  return JSON.parse({wait}__{}({})){suffix};",
            self.binding,
            args.join(", ")
        ));
        m.line("}");
        if !self.project_value {
            m.line(&format!(
                "{prefix}function {}(name, args) {{ return ({wait}{}(name, args)).value; }}",
                self.binding, self.name
            ));
        }
    }
}

fn install(m: &mut Module, name: &str) {
    m.line(&format!("vm.setProp(vm.global, '__{name}', {name})"));
    m.line(&format!("{name}.dispose()"));
}

fn emit(m: &mut Module, mode: Mode) {
    let queued = matches!(mode, Mode::Queued);
    let (port, prefix, wait) = if queued {
        ("queuedPort", "async ", "await ")
    } else {
        ("blockingPort", "", "")
    };
    for (path, bindings) in [
        ("node:worker_threads", &["parentPort", "workerData"][..]),
        ("./guest-json.mjs", &["GUEST_JSON_PRELUDE", "projectionFailureCode"]),
        ("./console.mjs", &["CONSOLE_PRELUDE", "installConsole"]),
        ("./guest-cpu.mjs", &["guestCpuBudget"]),
        ("./worker-evaluation.mjs", &["evaluator", "fail"]),
        ("./worker-port.mjs", &["encode", port]),
    ] {
        m.import("import", bindings, path);
    }
    m.line("");
    m.line("const { limits, code, quickjsEntry } = workerData");
    m.line("const valid = n => Number.isSafeInteger(n) && n > 0");
    m.line("if (typeof code !== 'string' || Buffer.byteLength(code) > limits.maxSourceBytes ||");
    for field in REQUIRED {
        m.line(&format!("  !valid(limits.{field}) ||"));
    }
    m.line("  typeof quickjsEntry !== 'string') throw new Error('INVALID_EXECUTOR_CONFIG')");
    m.line("const { getQuickJS } = await import(quickjsEntry)");
    if queued {
        m.line("const runtime = (await getQuickJS()).newRuntime()");
    } else {
        m.line("const vm = (await getQuickJS()).newContext()");
        m.line("const runtime = vm.runtime");
    }
    m.line("runtime.setMemoryLimit(limits.heapBytes)");
    m.line(&format!("runtime.setMaxStackSize({STACK_BYTES})"));
    if queued {
        m.line("const vm = runtime.newContext()");
    }
    m.line("const cpu = guestCpuBudget(limits.cpuMs)");
    m.line("runtime.setInterruptHandler(cpu.interrupted)");
    m.line("let projecting = false");
    m.line("const closed = () => projecting");
    m.line(&format!("const port = {port}(vm, cpu, closed)"));
    for method in METHODS {
        method.host(m);
    }
    m.line("const catalog = vm.newString(encode(workerData.catalog))");
    install(m, "catalog");
    m.line("installConsole(vm, parentPort, { limit: limits.maxLogBytes, dropped: workerData.dropped, projecting: closed })");
    m.line("const prelude = `");
    m.line("${CONSOLE_PRELUDE}");
    m.line("${GUEST_JSON_PRELUDE}");
    m.line("const TOOLS = JSON.parse(__catalog);");
    m.line("const tools = new Proxy(Object.create(null), {");
    m.line(
        "  get: (_, name) => typeof name === 'string' && name !== 'then' ? args => callTool(name, args) : undefined,",
    );
    m.line("});");
    for method in METHODS {
        method.guest(m, prefix, wait);
    }
    m.line("`");
    m.line("const evaluate = evaluator(vm, cpu, port, () => { projecting = true })");
    m.line("try {");
    m.line(&format!(
        "  if ({wait}evaluate(prelude, true) && {wait}evaluate(workerData.prelude ?? '', true)) {{"
    ));
    m.line(&format!(
        "    {wait}evaluate(`(function program() {{\\n${{code}}\\n}})()`, false)"
    ));
    m.line("  }");
    m.line("} catch (error) {");
    m.line("  fail(projectionFailureCode(error), error instanceof Error ? error.message : 'guest failure')");
    m.line("} finally {");
    if queued {
        m.line("  port.dispose()");
    }
    m.line("  vm.dispose()");
    if queued {
        m.line("  runtime.dispose()");
    }
    m.line("  parentPort.close()");
    m.line("}");
}
