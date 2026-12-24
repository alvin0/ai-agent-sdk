use super::super::{Module, quote};

/// A package glue function created once by the core runtime bridge. The
/// bridge is found on a core class under a registered symbol.
pub(super) struct CachedGlue {
    pub name: &'static str,
    pub owner: &'static str,
    pub symbol: &'static str,
    pub package: &'static str,
    pub factory: &'static str,
    pub hooks: &'static str,
}

impl CachedGlue {
    pub fn emit(self, module: &mut Module) {
        let Self {
            name,
            owner,
            symbol,
            package,
            factory,
            hooks,
        } = self;
        module.line("type Glue = <T>(method: string, ...args: unknown[]) => T");
        module.line("interface Bridge {");
        module.line("  glue(method: string, args: unknown[], hooks: object): unknown");
        module.line("}");
        module.line("let binding: Glue | undefined");
        module.line(&format!(
            "export function {name}(packageName = {}): Glue {{",
            quote(package)
        ));
        module.line("  if (binding) return binding");
        module.line(&format!("  const key = Symbol.for({})", quote(symbol)));
        module.line(&format!(
            "  const bridge = ({owner} as unknown as Record<symbol, Bridge | undefined>)[key]"
        ));
        module.line("  if (typeof bridge?.glue !== 'function') {");
        module
            .line("    throw new ModelError(`The ${packageName} package requires the core Rust runtime`, 'TRANSPORT')");
        module.line("  }");
        module.line(&format!(
            "  return binding = bridge.glue({}, [bridge], {hooks}) as Glue",
            quote(factory)
        ));
        module.line("}");
        module.line(&format!(
            "export const glue: Glue = (method, ...args) => {name}()(method, ...args)"
        ));
    }
}
