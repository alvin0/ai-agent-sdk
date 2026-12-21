use super::super::{Module, quote};

pub(super) enum Metadata {
    Binding {
        method: &'static str,
        frozen_fields: &'static [&'static str],
        path_literal: Option<&'static str>,
        shape: Option<&'static str>,
    },
    Operation {
        dialect: &'static str,
        operation: &'static str,
    },
}

pub(super) struct Protocol {
    pub name: &'static str,
    pub id: &'static str,
    pub dialect: &'static str,
    pub definition: &'static str,
    pub serialize: &'static str,
    pub body: &'static str,
    pub translate: &'static str,
    pub metadata: Metadata,
    pub headers: Option<&'static str>,
    pub factory: Option<Factory>,
}

pub(super) struct Factory {
    pub name: &'static str,
    pub options: &'static str,
    pub stream_controls: &'static [&'static str],
}

impl Protocol {
    pub fn dialect_field(module: &mut Module, name: &str, ty: &str, field: &str) {
        module.line(&format!("export const {name}: {ty} = metadata.defaultDialect.{field}"));
    }

    pub fn emit_metadata(&self, module: &mut Module) {
        let Metadata::Binding {
            method,
            frozen_fields,
            path_literal,
            shape,
        } = self.metadata
        else {
            return;
        };
        let dialect = self.dialect;
        let path = path_literal.map_or_else(|| "string".to_owned(), quote);
        let shape = shape.map_or_else(
            || format!("{{ defaultDialect: {dialect}; endpointPath: {path} }}"),
            str::to_owned,
        );
        module.line(&format!(
            "const metadata = JSON.parse(requireWireRuntime().{method}()) as {shape}"
        ));
        for field in frozen_fields {
            module.line(&format!("Object.freeze(metadata.defaultDialect.{field})"));
        }
        module.line("Object.freeze(metadata.defaultDialect)");
    }

    pub fn emit(&self, module: &mut Module) {
        let Self {
            name,
            id,
            dialect,
            definition,
            serialize,
            body,
            translate,
            metadata,
            headers,
            factory,
        } = self;
        let result = format!("ProtocolDefinition<{dialect}> & {definition}");
        let (indent, head, controls) = if let Some(factory) = factory {
            let Factory {
                name,
                options,
                stream_controls,
            } = factory;
            module.line(&format!(
                "export function {name}(options: {options} = {{}}): {result} {{"
            ));
            module.line(&format!("  const {{ {} }} = options", stream_controls.join(", ")));
            ("  ", "return".to_owned(), format!(", {}", stream_controls.join(", ")))
        } else {
            ("", format!("export const {name}: {result} ="), String::new())
        };
        module.line(&format!("{indent}{head} Object.freeze({{"));
        module.line(&format!("{indent}  kind: 'http-wire-protocol' as const,"));
        module.line(&format!("{indent}  apiVersion: 1 as const,"));
        module.line(&format!("{indent}  id: {id},"));
        match metadata {
            Metadata::Binding { .. } => {
                module.line(&format!("{indent}  defaultDialect: metadata.defaultDialect,"));
                module.line(&format!("{indent}  endpointPath: () => metadata.endpointPath,"));
            }
            Metadata::Operation {
                dialect: default,
                operation,
            } => {
                module.line(&format!("{indent}  defaultDialect: {default},"));
                module.line(&format!(
                    "{indent}  endpointPath: (_request: ProtocolRequest, dialect: {dialect}): string =>"
                ));
                module.line(&format!(
                    "{indent}    operation<{{ path: string }}>({}, dialect).path,",
                    quote(operation)
                ));
            }
        }
        if let Some(method) = headers {
            module.line(&format!(
                "{indent}  protocolHeaders: (dialect: {dialect}): Readonly<Record<string, string>> =>"
            ));
            module.line(&format!(
                "{indent}    decode(requireWireRuntime().{method}(encode(dialect))),"
            ));
        }
        module.line(&format!("{indent}  serialize: Object.defineProperty({{"));
        module.line(&format!(
            "{indent}    serialize(request: ProtocolRequest, dialect: {dialect}): Readonly<Record<string, unknown>> {{"
        ));
        module.line(&format!(
            "{indent}      return {serialize}(request, dialect) as unknown as Readonly<Record<string, unknown>>"
        ));
        module.line(&format!("{indent}    }},"));
        module.line(&format!("{indent}  }}.serialize,"));
        module.line(&format!(
            "{indent}    Symbol.for('@alvin0/ai-agent-sdk/provider-http-serialize-body'),"
        ));
        module.line(&format!("{indent}    {{ value: {body} }},"));
        module.line(&format!("{indent}  ),"));
        module.line(&format!("{indent}  translate: Object.defineProperty("));
        module.line(&format!(
            "{indent}    (events: AsyncIterable<ProtocolSseEvent>, request: ProtocolRequest, displayName: string):"
        ));
        module.line(&format!(
            "{indent}      AsyncGenerator<ProtocolStreamChunk> => {translate}(events, displayName, request{controls}),"
        ));
        module.line(&format!(
            "{indent}    Symbol.for('@alvin0/ai-agent-sdk/provider-http-codec'),"
        ));
        module.line(&format!(
            "{indent}    {{ value: Object.freeze({{ id: {id}{controls} }}) }},"
        ));
        module.line(&format!("{indent}  ),"));
        module.line(&format!("{indent}}})"));
        if let Some(factory) = factory {
            module.line("}");
            module.line(&format!("export const {name}: {result} = {}()", factory.name));
        }
    }
}
