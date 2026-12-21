use super::{
    Binding::{Type, Value},
    Module, link, quote,
};

struct DecisionFactory {
    adapter: &'static str,
    kind: &'static str,
    symbol: &'static str,
    missing_runtime: &'static str,
    adapter_factory: &'static str,
    adapter_options: &'static str,
    plugin_factory: &'static str,
    plugin_options: &'static str,
}

pub(super) fn emit(module: &mut Module) {
    link(module, false, &[Value("ModelError")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[
            Value("DecisionAdapter"),
            Value("defineDecisionProviderPlugin"),
            Type("DecisionProviderPlugin"),
        ],
        "@alvin0/ai-agent-sdk-decision-adapter",
    );
    link(
        module,
        false,
        &[
            Type("OpenAiDecisionAdapterOptions"),
            Type("OpenAiDecisionPluginOptions"),
        ],
        "./types.ts",
    );
    DecisionFactory {
        adapter: "DecisionAdapter",
        kind: "openai",
        symbol: "@alvin0/ai-agent-sdk/native-decision-adapter",
        missing_runtime: "The provider-openai/decisions package requires the core Rust decision runtime",
        adapter_factory: "openAiDecisionAdapter",
        adapter_options: "OpenAiDecisionAdapterOptions",
        plugin_factory: "openAiDecisionPlugin",
        plugin_options: "OpenAiDecisionPluginOptions",
    }
    .emit(module);
}

impl DecisionFactory {
    fn emit(self, module: &mut Module) {
        let Self {
            adapter,
            kind,
            symbol,
            missing_runtime,
            adapter_factory,
            adapter_options,
            plugin_factory,
            plugin_options,
        } = self;
        let kind = quote(kind);
        module.line("interface Factory {");
        module.line(&format!("  (kind: {kind}, options: {adapter_options}): {adapter}"));
        module.line(&format!(
            "  (kind: {kind}, options: {plugin_options}, hooks: object): DecisionProviderPlugin"
        ));
        module.line("}");
        module.line(&format!("const key = Symbol.for({})", quote(symbol)));
        module.line(&format!(
            "const factory = ({adapter} as unknown as Record<symbol, Factory | undefined>)[key]"
        ));
        module.line("function requireFactory(): Factory {");
        module.line(&format!(
            "  if (!factory) throw new ModelError({}, 'TRANSPORT')",
            quote(missing_runtime)
        ));
        module.line("  return factory");
        module.line("}");
        module.line(&format!(
            "export function {adapter_factory}(options: {adapter_options}): {adapter} {{"
        ));
        module.line(&format!("  return requireFactory()({kind}, options)"));
        module.line("}");
        module.line(&format!(
            "export function {plugin_factory}(options: {plugin_options}): DecisionProviderPlugin {{"
        ));
        module.line("  const create = requireFactory()");
        module.line(&format!(
            "  return create({kind}, options, {{ create, define: defineDecisionProviderPlugin }})"
        ));
        module.line("}");
    }
}
