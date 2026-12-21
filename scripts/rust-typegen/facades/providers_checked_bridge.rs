use super::super::{Module, quote};

pub(super) enum Requirement {
    Present(&'static [&'static str]),
    Function(&'static str),
    Enabled(&'static str),
}

pub(super) struct BridgeAccessor {
    pub name: &'static str,
    pub owner: &'static str,
    pub binding: &'static str,
    pub symbol: &'static str,
    pub runtime: &'static str,
    pub requirements: &'static [Requirement],
    pub missing: &'static str,
    pub error_code: Option<&'static str>,
}

impl BridgeAccessor {
    pub fn emit(self, module: &mut Module) {
        let Self {
            name,
            owner,
            binding,
            symbol,
            runtime,
            requirements,
            missing,
            error_code,
        } = self;
        module.line(&format!("export function {name}(): {binding} {{"));
        module.line(&format!("  const key = Symbol.for({})", quote(symbol)));
        module.line(&format!(
            "  const {runtime} = ({owner} as unknown as Record<symbol, {binding} | undefined>)[key]"
        ));
        let conditions = requirements
            .iter()
            .map(|requirement| match requirement {
                Requirement::Present(path) => format!("!{runtime}?.{}", path.join("?.")),
                Requirement::Function(function) => format!("typeof {runtime}?.{function} !== 'function'"),
                Requirement::Enabled(property) => format!("{runtime}?.{property} !== true"),
            })
            .collect::<Vec<_>>();
        module.line(&format!("  if ({}) {{", conditions.join(" || ")));
        let error = if let Some(code) = error_code {
            format!("new ModelError({}, {})", quote(missing), quote(code))
        } else {
            format!("new Error({})", quote(missing))
        };
        module.line(&format!("    throw {error}"));
        module.line("  }");
        module.line(&format!("  return {runtime}"));
        module.line("}");
    }
}

pub(super) fn nested_dispatch(module: &mut Module, name: &str, access: &str, hooks: &str) {
    module.line(&format!("function {name}<T>(method: string, args: unknown[]): T {{"));
    module.line(&format!("  const runtime = {access}()"));
    module.line(&format!("  return runtime.glue(method, [runtime, args], {hooks}) as T"));
    module.line("}");
}

pub(super) fn iterator_hooks(module: &mut Module, name: &str, entries: &[(&str, &str)], generator: &str) {
    module.line(&format!("const {name} = {{"));
    for (key, binding) in entries {
        if key == binding {
            module.line(&format!("  {binding},"));
        } else {
            module.line(&format!("  {key}: {binding},"));
        }
    }
    module.line(&format!("  {generator}: async function* () {{}},"));
    module.line("}");
}
