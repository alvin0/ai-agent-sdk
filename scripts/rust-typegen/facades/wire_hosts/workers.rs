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
    packet: &'static str,
    fields: &'static [(&'static str, Field)],
}
const METHODS: &[Method] = &[
    Method {
        binding: "callTool",
        packet: "call",
        fields: &[
            ("tool", Field::Text),
            ("args", Field::Arguments),
            ("retain", Field::Retain),
        ],
    },
    Method {
        binding: "loadResult",
        packet: "load",
        fields: &[("handle", Field::Text)],
    },
];
const REQUIRED: &[&str] = &[
    "cpuMs",
    "heapBytes",
    "maxReplyBytes",
    "maxProjectionBytes",
    "maxSourceBytes",
];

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
}

fn install(m: &mut Module, name: &str) {
    m.line(&format!("vm.setProp(vm.global, '__{name}', {name})"));
    m.line(&format!("{name}.dispose()"));
}

fn emit(m: &mut Module, mode: Mode) {
    let queued = matches!(mode, Mode::Queued);
    let (port, wait) = if queued {
        ("queuedPort", "await ")
    } else {
        ("blockingPort", "")
    };
    for (path, bindings) in [
        ("node:worker_threads", &["parentPort", "workerData"][..]),
        ("./guest-json.mjs", &["projectionFailureCode"]),
        ("./console.mjs", &["installConsole"]),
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
    m.line("runtime.setMaxStackSize(limits.stackBytes)");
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
    m.line("const prelude = workerData.guestApi");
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
