use super::Module;

pub(super) enum BridgeSource {
    Factory(&'static str),
    Symbol(&'static str, &'static str),
}

pub(super) struct Bridge {
    pub(super) name: &'static str,
    pub(super) source: BridgeSource,
    pub(super) prefix: Option<&'static str>,
    pub(super) exported: bool,
}

impl Bridge {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            source,
            prefix,
            exported,
        } = self;
        let visibility = if exported { "export " } else { "" };
        let receiver = if prefix.is_some() {
            "receiver: object | undefined, "
        } else {
            ""
        };
        let hooks = if prefix.is_some() { "" } else { ", hooks: object" };
        module.line("type GlueBridge = { glue?: (method: string, args: unknown[], hooks: object) => unknown }");
        module.line(&format!(
            "{visibility}function {name}<T>(method: string, {receiver}args: unknown[]{hooks}): T {{"
        ));
        let optional = match source {
            BridgeSource::Factory(factory) => {
                module.line(&format!(
                    "  const runtime: ReturnType<typeof {factory}> & GlueBridge = {factory}()"
                ));
                ""
            }
            BridgeSource::Symbol(ctor, key) => {
                module.line(&format!("  const key = Symbol.for({})", super::quote(key)));
                module.line(&format!(
                    "  const runtime = ({ctor} as unknown as Record<symbol, GlueBridge | undefined>)[key]"
                ));
                "?"
            }
        };
        module.line(&format!("  if (typeof runtime{optional}.glue !== 'function') {{"));
        module.line(
            "    throw new ModelError('The provider-openai package requires the core Rust runtime', 'TRANSPORT')",
        );
        module.line("  }");
        let (operation, args) = prefix.map_or_else(
            || ("method".to_owned(), "args"),
            |prefix| (format!("{} + method", super::quote(prefix)), "[receiver, args]"),
        );
        module.line(&format!("  return runtime.glue({operation}, {args}, hooks) as T"));
        module.line("}");
    }
}
