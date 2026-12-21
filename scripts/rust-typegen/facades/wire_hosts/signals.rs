//! Cancellation transports differ in signal optionality and ownership of
//! pending rejections if a synchronous bridge entry fails.
use super::Module;
enum Input {
    Optional,
    Dependent,
    Pending,
    Iterable,
}
struct Race {
    name: &'static str,
    input: Input,
    operation: &'static str,
}
impl Race {
    fn emit(self, m: &mut Module) {
        let (star, args, output, packet) = match self.input {
            Input::Optional => (
                "",
                "pending: Promise<T>, signal: AbortSignal | undefined",
                "Promise",
                "pending, signal",
            ),
            Input::Dependent => (
                "",
                "promise: Promise<T>, parent: AbortSignal",
                "Promise",
                "promise, parent",
            ),
            Input::Pending => (
                "",
                "pending: Promise<T>, signal: AbortSignal",
                "Promise",
                "pending, signal",
            ),
            Input::Iterable => (
                "*",
                "iterable: AsyncIterable<T>, signal: AbortSignal",
                "AsyncGenerator",
                "iterable, signal",
            ),
        };
        let op = self.operation;
        m.line("");
        m.line(&format!(
            "export async function{star} {}<T>({args}): {output}<T> {{",
            self.name
        ));
        match self.input {
            Input::Optional | Input::Dependent => {
                let call =
                    format!("requireA2ARustRuntime().a2aLinkJs('c1sScope', ['{op}', {packet}], {{}}) as {output}<T>");
                if matches!(self.input, Input::Optional) {
                    m.line("  if (signal === undefined) return pending");
                    m.line(&format!("  return await ({call})"));
                } else {
                    m.line(&format!("  return {call}"));
                }
            }
            Input::Pending | Input::Iterable => {
                let call = format!("requireProviderHttpRuntime().glue('{op}', [{packet}], httpHooks) as {output}<T>");
                if matches!(self.input, Input::Pending) {
                    m.line("  try {");
                    m.line(&format!("    return {call}"));
                    m.line("  } catch (error) {");
                    m.line("    void pending.catch(() => undefined)");
                    m.line("    throw error");
                    m.line("  }");
                } else {
                    m.line(&format!("  yield* {call}"));
                }
            }
        }
        m.line("}");
    }
}
pub(super) fn http(m: &mut Module) {
    m.import("import", &["ModelError"], "@alvin0/ai-agent-sdk-core");
    m.import("import", &["requireProviderHttpRuntime"], "./bridge.ts");
    m.line("export const httpHooks = { ModelError, asyncGenerator: async function* () {} }");
    Race {
        name: "raceWithSignal",
        input: Input::Pending,
        operation: "httpRace",
    }
    .emit(m);
    Race {
        name: "withAbortSignal",
        input: Input::Iterable,
        operation: "httpWithAbortSignal",
    }
    .emit(m);
}
pub(super) fn a2a(m: &mut Module) {
    m.import("import", &["requireA2ARustRuntime"], "./rust-runtime/index.ts");
    Race {
        name: "raceWithSignal",
        input: Input::Optional,
        operation: "race",
    }
    .emit(m);
    Race {
        name: "abortable",
        input: Input::Dependent,
        operation: "abortable",
    }
    .emit(m);
}
