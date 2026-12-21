use super::{Module, quote};

pub(super) struct Stream {
    pub(super) source: &'static str,
    pub(super) deadline: &'static str,
    pub(super) close_deadline: &'static str,
    pub(super) on_timeout: &'static str,
    pub(super) enabled: &'static str,
    pub(super) before_close: &'static str,
    pub(super) pull_task: &'static str,
    pub(super) close_task: &'static str,
    pub(super) pull_effect: &'static str,
    pub(super) close_effect: &'static str,
    pub(super) timeout_effect: &'static str,
    pub(super) timeout_fault: &'static str,
    pub(super) close_error: &'static str,
}

impl Stream {
    pub(super) fn emit(&self, module: &mut Module) {
        let Self {
            source,
            deadline,
            close_deadline,
            on_timeout,
            enabled,
            before_close,
            pull_task,
            close_task,
            pull_effect,
            close_effect,
            timeout_effect,
            timeout_fault,
            close_error,
        } = self;
        module.line(&format!(
            "  if (!leafPolicy({}, numberFact({deadline}))) {{",
            quote(enabled)
        ));
        module.line(&format!("    yield* {source}"));
        module.line("    return");
        module.line("  }");
        module.line(&format!("  const iterator = {source}[Symbol.asyncIterator]()"));
        module.line("  let exhausted = false");
        module.line("  try {");
        module.line("    while (true) {");
        module.line(&format!(
            "      const result = await runHostEffect({}, {deadline}, {}, () => iterator.next(),",
            quote(pull_task),
            quote(pull_effect)
        ));
        module.line(&format!(
            "        new Map([[{}, () => {{ throw {on_timeout}() }}]]))",
            quote(timeout_effect)
        ));
        module.line("      if (result.done === true) {");
        module.line("        exhausted = true");
        module.line("        return");
        module.line("      }");
        module.line("      yield result.value");
        module.line("    }");
        module.line("  } finally {");
        module.line("    if (!exhausted) {");
        module.line(&format!(
            "      leafPolicy({}, numberFact({close_deadline}))",
            quote(before_close)
        ));
        module.line("      const close = iterator.return?.bind(iterator)");
        module.line("      if (close !== undefined) {");
        module.line(&format!(
            "        await runHostEffect({}, {close_deadline}, {}, close, new Map(), error =>",
            quote(close_task),
            quote(close_effect)
        ));
        module.line(&format!(
            "          typeof error === 'object' && error !== null && {} in error",
            quote(timeout_fault)
        ));
        module.line(&format!(
            "            ? new Error({} + {close_deadline} + 'ms') : error)",
            quote(close_error)
        ));
        module.line("      }");
        module.line("    }");
        module.line("  }");
    }
}
