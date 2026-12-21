use super::super::{Module, quote};

pub(super) struct PluginFactory {
    pub adapter: &'static str,
    pub define: &'static str,
    pub plugin: &'static str,
    pub symbol: &'static str,
    pub family: &'static str,
    pub package: &'static str,
    pub create_adapter: &'static str,
    pub create_plugin: &'static str,
    pub adapter_options: &'static str,
    pub plugin_options: &'static str,
}

impl PluginFactory {
    pub fn emit(self, module: &mut Module) {
        let Self {
            adapter,
            define,
            plugin,
            symbol,
            family,
            package,
            create_adapter,
            create_plugin,
            adapter_options,
            plugin_options,
        } = self;
        let kind = quote(family);
        module.line("interface Factory {");
        module.line(&format!("  (kind: {kind}, options: {adapter_options}): {adapter}"));
        module.line(&format!(
            "  (kind: {kind}, options: {plugin_options}, hooks: object): {plugin}"
        ));
        module.line("}");
        module.line(&format!("const key = Symbol.for({})", quote(symbol)));
        module.line(&format!(
            "const factory = ({adapter} as unknown as Record<symbol, Factory | undefined>)[key]"
        ));
        module.line("function requireFactory(): Factory {");
        let message = format!("The {package} package requires the core Rust decision runtime");
        module.line(&format!(
            "  if (!factory) throw new ModelError({}, 'TRANSPORT')",
            quote(&message)
        ));
        module.line("  return factory");
        module.line("}");
        module.line(&format!(
            "export function {create_adapter}(options: {adapter_options}): {adapter} {{"
        ));
        module.line(&format!("  return requireFactory()({kind}, options)"));
        module.line("}");
        module.line(&format!(
            "export function {create_plugin}(options: {plugin_options}): {plugin} {{"
        ));
        module.line("  const create = requireFactory()");
        module.line(&format!(
            "  return create({kind}, options, {{ create, define: {define} }})"
        ));
        module.line("}");
    }
}
