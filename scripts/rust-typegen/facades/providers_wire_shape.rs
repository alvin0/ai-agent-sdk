use super::super::{
    Binding::{Type, Value},
    Module, link, quote,
};

pub(super) struct WireRuntime {
    pub package: &'static str,
    pub translator: &'static str,
    pub serialize: &'static str,
    pub operations: &'static [WireOperation],
    pub handle: Handle,
}

pub(super) struct WireOperation {
    pub name: &'static str,
    pub params: &'static [&'static str],
}

pub(super) enum Handle {
    Sse,
    Data,
    Separate(&'static str, &'static str),
}

impl WireRuntime {
    pub fn binding_contract(&self, module: &mut Module, handle: &str, binding: &str, exported: bool) {
        let visibility = if exported { "export " } else { "" };
        module.line(&format!("{visibility}interface {handle} {{"));
        let data_only = matches!(self.handle, Handle::Data);
        let event = if data_only { "" } else { "event: string | undefined, " };
        module.line(&format!("  push({event}data: string): string"));
        if matches!(self.handle, Handle::Data) {
            module.line("  pushPacket(data: Uint8Array): string");
            module.line("  pushBytes?(bytes: Uint8Array, limits: string): Uint8Array");
        }
        module.line("  finish(): string");
        module.line("  free?(): void");
        module.line("}");
        let optional = if data_only { "" } else { "?" };
        module.line(&format!("export interface {binding} {{"));
        module.line(&format!(
            "  readonly {}: new (displayName: string, options{optional}: string) => {handle}",
            self.translator
        ));
        module.line(&format!(
            "  {}(request: string, dialect: string): string",
            self.serialize
        ));
        if matches!(self.handle, Handle::Data) {
            module.line("  readonly ChatSlotPlan?: new (header: string, dialect: string) => {");
            module.line("    envelope(): string");
            module.line("    literals?(): string");
            module.line("    operations(tags: string): string");
            module.line("    body?(tags: string, payload: Uint8Array): Uint8Array");
            module.line("    bodyText?(tags: string, payload: string): string");
            module.line("    free?(): void");
            module.line("  }");
            module.line("  chatSlots?(header: string, settings: string, tags: string, output: number): string");
            module.line("  chatProject?(request: string, dialect: string): string");
        }
        for operation in self.operations {
            let params = operation
                .params
                .iter()
                .map(|param| format!("{param}: string"))
                .collect::<Vec<_>>();
            module.line(&format!("  {}({}): string", operation.name, params.join(", ")));
        }
        module.line("}");
    }

    pub fn emit(&self, module: &mut Module) {
        link(
            module,
            false,
            &[Value("MODEL_ERROR_CODES"), Value("ModelError")],
            "@alvin0/ai-agent-sdk-core",
        );
        match self.handle {
            Handle::Separate(binding, path) => {
                link(module, false, &[Type(binding)], path);
                module.line(&format!("export type WireRuntime = {binding}"));
            }
            Handle::Sse => self.binding_contract(module, "TranslatorHandle", "WireRuntime", false),
            Handle::Data => self.binding_contract(module, "ChatTranslator", "WireRuntime", false),
        }
        module.line("type RustBackend = 'native' | 'wasm'");
        module.line("let current: { readonly backend: RustBackend; readonly binding: WireRuntime } | undefined");
        module.line("export function getWireRuntime(): WireRuntime | undefined {");
        module.line("  return current?.binding");
        module.line("}");
        module.line("export function requireWireRuntime(): WireRuntime {");
        module.line("  if (current === undefined) {");
        let error = format!(
            "@alvin0/ai-agent-sdk-{} requires a native or WASM Rust runtime",
            self.package
        );
        module.line(&format!(
            "    throw new ModelError({}, MODEL_ERROR_CODES.UNSUPPORTED_OPTION)",
            quote(&error)
        ));
        module.line("  }");
        module.line("  return current.binding");
        module.line("}");
        module.line("export function rustRuntimeBackend(): RustBackend | undefined {");
        module.line("  return current?.backend");
        module.line("}");
        module.line("export function installRustRuntime(backend: RustBackend, binding: WireRuntime): boolean {");
        module.line("  if (current?.backend === 'native') return true");
        let bindings = [self.translator, self.serialize]
            .into_iter()
            .chain(self.operations.iter().map(|operation| operation.name));
        let required = bindings
            .map(|binding| format!("typeof binding.{binding} !== 'function'"))
            .collect::<Vec<_>>();
        module.line(&format!("  if ({}) return false", required.join(" || ")));
        module.line("  current = { backend, binding }");
        module.line("  return true");
        module.line("}");
    }
}

pub(super) enum JsonEncoding {
    Bytes,
    Standard,
}

impl JsonEncoding {
    pub fn imports(&self, module: &mut Module) {
        let bindings: &[super::super::Binding] = match self {
            Self::Bytes => &[Value("decode"), Value("encode")],
            Self::Standard => &[Value("decode")],
        };
        link(module, false, bindings, "./internal/json.ts");
    }

    pub fn entry(&self) -> &'static str {
        match self {
            Self::Bytes => "encode",
            Self::Standard => "JSON.stringify",
        }
    }
}

pub(super) struct Serializer {
    pub function: &'static str,
    pub method: &'static str,
    pub options: &'static str,
    pub parameter: &'static str,
    pub encoding: JsonEncoding,
}

impl Serializer {
    pub fn emit(&self, module: &mut Module) {
        let Self {
            function,
            method,
            options,
            parameter,
            encoding,
        } = self;
        let encode = encoding.entry();
        module.line(&format!(
            "export function {function}(request: ProtocolRequest, {parameter}: {options}): WireRequest {{"
        ));
        let body = format!("{}Body", function.trim_end_matches("Request"));
        module.line(&format!(
            "  return JSON.parse({body}(request, {parameter})) as WireRequest"
        ));
        module.line("}");
        module.line(&format!(
            "export function {body}(request: ProtocolRequest, {parameter}: {options}): string {{"
        ));
        module.line("  const runtime = requireWireRuntime()");
        module.line(&format!(
            "  const packet = runtime.{method}(encodeWireRequest(request, {encode}),"
        ));
        module.line(&format!("    {encode}({parameter}))"));
        module.line(r#"  if (packet.startsWith('{"value":')) return packet.slice(9, -1)"#);
        module.line("  return decode<never>(packet)");
        module.line("}");
        // Responses never serializes transport fields (provider, signal).
        // Keep the packet projection ahead of both the history and cold paths.
        let fields: &[&str] = match *method {
            "responsesSerialize" => &[
                "messages",
                "system",
                "model",
                "tools",
                "toolChoice",
                "reasoningEffort",
                "outputFormat",
                "temperature",
                "topP",
            ],
            _ => &[],
        };
        encode_wire_request(module, fields);
    }
}

pub(super) fn encode_wire_request(module: &mut Module, fields: &[&str]) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    if !fields.is_empty() {
        link(module, false, &[Value("captureMessages")], "./internal/capture.ts");
    }
    module.line("const historyReader = Symbol.for('@alvin0/ai-agent-sdk/read-encoded-run-history')");
    module.line("function encodeWireRequest(request: ProtocolRequest, encode: (value: unknown) => string): string {");
    if fields.is_empty() {
        module.line("  const { options, maxTokens } = request");
    } else {
        module.line("  const options = {");
        for field in fields {
            module.line(&format!("    {field}: request.options.{field},"));
        }
        module.line("  }");
        module.line("  const { maxTokens } = request");
    }
    module.line("  const read = Object.getOwnPropertyDescriptor(ModelAdapter, historyReader)?.value as");
    module.line("    ((messages: ProtocolRequest['options']['messages']) => string | undefined) | undefined");
    if fields.is_empty() {
        module.line("  if (read === undefined || options === null || typeof options !== 'object') return encode({ options, maxTokens })");
        module.line("  const messages = Object.getOwnPropertyDescriptor(options, 'messages')?.value as ProtocolRequest['options']['messages']");
        module.line("  const history = read(messages)");
        module.line("  if (history === undefined || 'toJSON' in options || 'toJSON' in messages) return encode({ options, maxTokens })");
    } else {
        module.line("  const history = read?.(options.messages)");
        module.line("  if (history === undefined) return encode({ options: { ...options, messages: captureMessages(options.messages) }, maxTokens })");
    }
    module.line("  const metadata = encode({ ...options, messages: undefined })");
    module.line("  if (!metadata.startsWith('{') || !metadata.endsWith('}')) return encode({ options, maxTokens })");
    module.line("  const separator = metadata.length === 2 ? '' : ','");
    module.line(r#"  const cap = maxTokens === undefined ? '' : ',"maxTokens":' + encode(maxTokens)"#);
    module.line(
        r#"  return '{"options":' + metadata.slice(0, -1) + separator + '"messages":' + history + '}' + cap + '}'"#,
    );
    module.line("}");
}

pub(super) fn json_envelope(module: &mut Module, syntax_input: bool) {
    link(module, false, &[Value("ModelError")], "@alvin0/ai-agent-sdk-core");
    module.line("type Cause = { name: string; message: string }");
    let syntax = if syntax_input { "; syntaxInput?: string" } else { "" };
    module.line(&format!(
        "type Result<T> = {{ value: T }} | {{ error: {{ code: string; message: string; cause?: Cause }}{syntax} }}"
    ));
    module.line("export function encode(value: unknown): string {");
    module.line("  return JSON.stringify(value, (_key: string, item: unknown) => {");
    module.line("    if (!(item instanceof Uint8Array)) return item");
    module.line("    let bytes = ''");
    module.line("    for (const byte of item) bytes += String.fromCharCode(byte)");
    module.line("    return { $bytes: btoa(bytes) }");
    module.line("  })");
    module.line("}");
    module.line("export function decode<T>(json: string, rawFrame?: string): T {");
    module.line("  const result = JSON.parse(json) as Result<T>");
    module.line("  if ('value' in result) return result.value");
    module.line("  const { code, message, cause } = result.error");
    module.line("  if (cause === undefined) throw new ModelError(message, code)");
    let raw = if syntax_input {
        "result.syntaxInput ?? rawFrame"
    } else {
        "rawFrame"
    };
    module.line(&format!(
        "  throw new ModelError(message, code, {{ cause: rehydrateCause(cause, {raw}) }})"
    ));
    module.line("}");
    rehydrate_cause(module, true);
}

fn rehydrate_cause(module: &mut Module, typed_cause: bool) {
    module.line("function rehydrateCause(cause: Cause, rawFrame?: string): Error {");
    if typed_cause {
        module.line("  if (cause.name === 'TypeError') return new TypeError(cause.message)");
    }
    module.line("  if (cause.name === 'SyntaxError') {");
    module.line("    if (rawFrame !== undefined) {");
    module.line("      try { JSON.parse(rawFrame) } catch (error) { if (error instanceof SyntaxError) return error }");
    module.line("    }");
    module.line("    return new SyntaxError(cause.message)");
    module.line("  }");
    module.line("  return Object.assign(new Error(cause.message), { name: cause.name })");
    module.line("}");
}

pub(super) fn detailed_envelope(module: &mut Module, operation: &str, facts: &[(&str, &str, Option<&str>)]) {
    link(
        module,
        false,
        &[Value("ModelError"), Value("ProviderRequestId")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Value("requireWireRuntime")], "./rust-runtime.ts");
    module.line("type Cause = { readonly name: string; readonly message: string }");
    module.line("export interface WireError {");
    module.line("  readonly code: string");
    module.line("  readonly message: string");
    module.line("  readonly cause?: Cause");
    for (name, ty, _) in facts {
        module.line(&format!("  readonly {name}?: {ty}"));
    }
    module.line("}");
    module.line("export function decode<T>(json: string): T {");
    module.line("  const result = JSON.parse(json) as { value: T } | { error: WireError }");
    module.line("  if ('value' in result) return result.value");
    module.line("  throw modelError(result.error)");
    module.line("}");
    module.line("export function operation<T>(name: string, input: unknown): T {");
    module.line(&format!(
        "  return decode<T>(requireWireRuntime().{operation}(name, JSON.stringify(input ?? null)))"
    ));
    module.line("}");
    module.line("export function modelError(error: WireError, syntaxInput?: string): ModelError {");
    module.line("  return new ModelError(error.message, error.code, {");
    module.line("    ...error.cause === undefined ? {} : { cause: rehydrateCause(error.cause, syntaxInput) },");
    for (name, _, converter) in facts {
        let value = converter.map_or_else(
            || format!("error.{name}"),
            |converter| format!("{converter}(error.{name})"),
        );
        module.line(&format!(
            "    ...error.{name} === undefined ? {{}} : {{ {name}: {value} }},"
        ));
    }
    module.line("  })");
    module.line("}");
    rehydrate_cause(module, false);
}
