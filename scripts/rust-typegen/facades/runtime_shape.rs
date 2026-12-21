use super::{Module, quote};

pub(super) struct Runtime {
    pub(super) accessor: &'static str,
    pub(super) requirement: &'static str,
    pub(super) missing: &'static str,
}

impl Runtime {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            accessor,
            requirement,
            missing,
        } = self;
        module.line(&format!("export function {accessor}(): RustRuntime {{"));
        module.line("  const runtime = getRustRuntime()");
        module.line(&format!("  if (typeof runtime?.{requirement} !== 'function') {{"));
        module.line(&format!("    throw new Error({})", quote(missing)));
        module.line("  }");
        module.line("  return runtime");
        module.line("}");
    }
}

pub(super) struct TextComparison {
    pub(super) function: &'static str,
    pub(super) accessor: &'static str,
    pub(super) text_binding: &'static str,
    pub(super) units_binding: &'static str,
}

impl TextComparison {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            function,
            accessor,
            text_binding,
            units_binding,
        } = self;
        module.line(&format!(
            "export function {function}(actual: unknown, expected: string): boolean {{"
        ));
        module.line("  if (typeof actual !== 'string') return false");
        module.line(&format!("  const runtime = {accessor}()"));
        module.line(&format!(
            "  if (runtime.{text_binding} !== undefined) return runtime.{text_binding}(actual, expected)"
        ));
        module.line(&format!(
            "  return runtime.{units_binding}!(utf16Units(actual), utf16Units(expected))"
        ));
        module.line("}");
    }
}
