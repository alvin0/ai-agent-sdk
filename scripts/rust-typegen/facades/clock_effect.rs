//! Signal-bound host timers. Deadlines, retry caps and the error constructors
//! stay in Rust. The capability owns only the handle and its abort listener.
use super::Module;

pub(super) enum Clock {
    Host,
    Device,
}

pub(super) fn emit(module: &mut Module, clock: Clock) {
    let (signature, source, reason, optional) = match clock {
        Clock::Host => (
            "export function waitForTimer(ms: number, signal: AbortSignal, unref: boolean)",
            "globalThis.",
            "signal.reason",
            "",
        ),
        Clock::Device => (
            "export function sleep(ms: number, signal: AbortSignal | undefined, timer: CopilotTimer)",
            "timer.",
            "deviceAborted()",
            "?",
        ),
    };
    module.line(&format!("{signature}: Promise<void> {{"));
    if matches!(clock, Clock::Device) {
        module.line(&format!(
            "  if (signal?.aborted === true) return Promise.reject({reason})"
        ));
    }
    module.line("  return new Promise<void>((resolve, reject) => {");
    module.line("    const abort = () => {");
    module.line(&format!("      {source}clearTimeout(handle)"));
    module.line(&format!("      reject({reason})"));
    module.line("    }");
    module.line(&format!("    const handle = {source}setTimeout(() => {{"));
    module.line(&format!("      signal{optional}.removeEventListener('abort', abort)"));
    module.line("      resolve()");
    module.line("    }, ms)");
    if matches!(clock, Clock::Host) {
        module.line("    if (unref) (handle as unknown as { unref?(): void }).unref?.()");
        module.line("    try { signal.addEventListener('abort', abort, { once: true }) }");
        module.line("    catch (error) { globalThis.clearTimeout(handle); reject(error) }");
    } else {
        module.line("    signal?.addEventListener('abort', abort, { once: true })");
    }
    module.line("  })");
    module.line("}");
}
