use super::super::{
    Binding::{Type, Value},
    Module, Parameter, link,
};
use super::wire_shape::JsonEncoding;

pub(super) enum Controls {
    None,
    Direct(&'static str),
    OptionalRequest(&'static [&'static str]),
}

pub(super) struct SseTranslator {
    pub handle: &'static str,
    pub function: &'static str,
    pub public: bool,
    pub parameter: Option<Parameter>,
    pub controls: Controls,
}

pub(super) fn sse_imports(module: &mut Module, imports: &[super::super::Binding], encoding: JsonEncoding) {
    link(module, false, imports, "./contract.ts");
    encoding.imports(module);
    link(
        module,
        false,
        &[Value("requireWireRuntime")],
        "./internal/rust-runtime.ts",
    );
}

impl SseTranslator {
    pub fn emit(self, module: &mut Module) {
        let Self {
            handle,
            function,
            public,
            parameter,
            controls,
        } = self;
        module.line("interface Translation {");
        module.line("  readonly chunks: ProtocolStreamChunk[]");
        module.line("  readonly terminal: boolean");
        module.line("}");
        let export = if public { "export " } else { "" };
        let parameter = parameter.map_or_else(String::new, |param| {
            let ty = param.ty.render(&mut module.counts, 0, 0);
            let optional = if param.optional { "?" } else { "" };
            format!(", {}{optional}: {ty}", param.name)
        });
        module.line(&format!(
            "{export}async function* {function}(events: AsyncIterable<ProtocolSseEvent>, displayName: string{parameter}):"
        ));
        module.line("  AsyncGenerator<ProtocolStreamChunk> {");
        module.line("  const runtime = requireWireRuntime()");
        let argument = match controls {
            Controls::None => String::new(),
            Controls::Direct(name) => format!(", encode({name})"),
            Controls::OptionalRequest(fields) => {
                module.line("  const options = request?.options");
                let fields = fields
                    .iter()
                    .map(|field| format!("{field}: options.{field}"))
                    .collect::<Vec<_>>();
                format!(
                    ", options === undefined ? undefined : encode({{ {} }})",
                    fields.join(", ")
                )
            }
        };
        module.line(&format!(
            "  const translator = new runtime.{handle}(displayName{argument})"
        ));
        module.line("  try {");
        module.line("    for await (const event of events) {");
        module.line("      const result = decode<Translation>(translator.push(event.event, event.data), event.data)");
        module.line("      yield* result.chunks");
        module.line("      if (result.terminal) {");
        module.line("        yield* decode<ProtocolStreamChunk[]>(translator.finish())");
        module.line("        return");
        module.line("      }");
        module.line("    }");
        module.line("    yield* decode<ProtocolStreamChunk[]>(translator.finish())");
        module.line("  } finally {");
        module.line("    translator.free?.()");
        module.line("  }");
        module.line("}");
    }
}

pub(super) struct DataTranslator {
    pub handle: &'static str,
    pub options: &'static str,
    pub exceptional_number: &'static str,
    pub chunk_kind: &'static str,
    pub record: &'static str,
    pub field: &'static str,
}

impl DataTranslator {
    pub fn emit(self, module: &mut Module) {
        let Self {
            handle,
            options,
            exceptional_number,
            chunk_kind,
            record,
            field,
        } = self;
        module.line("const dataPackets = Symbol.for('@alvin0/ai-agent-sdk.provider-sse-data-packets.v1')");
        module.line("const translatedPackets = Symbol.for('@alvin0/ai-agent-sdk.provider-sse-translated.v1')");
        module.line("type Feed = (bytes: Uint8Array, limits: string, done: boolean) => Uint8Array");
        module.line("type BatchSource = {");
        module.line("  [translatedPackets]?: (feed: Feed) => AsyncIterable<string> | undefined");
        module.line("  [dataPackets]?: () => AsyncIterable<Uint8Array>");
        module.line("}");
        module.line("interface Translation {");
        module.line("  readonly chunks: ProtocolStreamChunk[]");
        module.line("  readonly error?: WireError");
        module.line("  readonly syntaxInput?: string");
        module.line("}");
        module.line(&format!(
            "async function* translate(events: AsyncIterable<ProtocolSseEvent>, displayName: string, options: {options}):"
        ));
        module.line("  AsyncGenerator<ProtocolStreamChunk> {");
        module.line(&format!(
            "  const translator = new (requireWireRuntime().{handle})(displayName, JSON.stringify(options))"
        ));
        module.line("  try {");
        module.line("    const source = events as AsyncIterable<ProtocolSseEvent> & BatchSource");
        module.line("    const translated = translator.pushBytes && source[translatedPackets]?.(translator.pushBytes.bind(translator))");
        module.line("    const packets = translated ? undefined : source[dataPackets]?.()");
        module.line("    if (translated) {");
        module.line("      for await (const packet of translated) for (const chunk of unpack(packet)) yield chunk");
        module.line("    } else if (packets !== undefined) {");
        module.line("      for await (const packet of packets) for (const chunk of unpack(translator.pushPacket(packet))) yield chunk");
        module.line("    } else {");
        module.line("      for await (const event of events) for (const chunk of unpack(translator.push(event.data))) yield chunk");
        module.line("    }");
        module.line(&format!(
            "    const {{ chunks, {exceptional_number} }} = decode<{{ chunks: ProtocolStreamChunk[]; {exceptional_number}?: boolean }}>(translator.finish())"
        ));
        module.line("    for (const chunk of chunks) {");
        module.line(&format!(
            "      yield {exceptional_number} && chunk.type === '{chunk_kind}'"
        ));
        module.line(&format!(
            "        ? {{ ...chunk, {record}: {{ ...chunk.{record}, {field}: Number.NaN }} }}"
        ));
        module.line("        : chunk");
        module.line("    }");
        module.line("  } finally {");
        module.line("    translator.free?.()");
        module.line("  }");
        module.line("}");
        module.line("function* unpack(encoded: string): Iterable<ProtocolStreamChunk> {");
        module.line("  const result = decode<Translation>(encoded)");
        module.line("  yield* result.chunks");
        module.line("  if (result.error !== undefined) throw modelError(result.error, result.syntaxInput)");
        module.line("}");
    }
}

pub(super) fn data_translator_exports(
    module: &mut Module,
    from_options: &str,
    from_request: &str,
    options: &str,
    fields: &[&str],
    extras: &[&str],
) {
    module.line(&format!(
        "export function {from_options}(events: AsyncIterable<ProtocolSseEvent>, displayName: string, options: {options} = {{}}):"
    ));
    module.line("  AsyncGenerator<ProtocolStreamChunk> {");
    module.line("  return translate(events, displayName, options)");
    module.line("}");
    let params = extras
        .iter()
        .map(|name| format!(", {name}: boolean | undefined"))
        .collect::<String>();
    module.line(&format!(
        "export function {from_request}(events: AsyncIterable<ProtocolSseEvent>, displayName: string, request: ProtocolRequest{params}):"
    ));
    module.line("  AsyncGenerator<ProtocolStreamChunk> {");
    module.line(&format!("  const {{ {} }} = request.options", fields.join(", ")));
    let arguments = fields.iter().chain(extras).copied().collect::<Vec<_>>();
    module.line(&format!(
        "  return translate(events, displayName, {{ {} }})",
        arguments.join(", ")
    ));
    module.line("}");
}

pub(super) fn translate_types() -> [super::super::Binding; 3] {
    [
        Type("ProtocolRequest"),
        Type("ProtocolSseEvent"),
        Type("ProtocolStreamChunk"),
    ]
}

pub(super) fn direct_translator(module: &mut Module, name: &str, options: &str, delegate: &str) {
    module.line(&format!(
        "export function {name}(events: AsyncIterable<ProtocolSseEvent>, displayName: string, options: {options} = {{}}):"
    ));
    module.line("  AsyncGenerator<ProtocolStreamChunk> {");
    module.line(&format!("  return {delegate}(events, displayName, options)"));
    module.line("}");
}

pub(super) fn request_translator(module: &mut Module, name: &str, delegate: &str, fields: &[&str]) {
    module.line(&format!(
        "export function {name}(events: AsyncIterable<ProtocolSseEvent>, displayName: string, request: ProtocolRequest):"
    ));
    module.line("  AsyncGenerator<ProtocolStreamChunk> {");
    let fields = fields
        .iter()
        .map(|field| format!("{field}: request.options.{field}"))
        .collect::<Vec<_>>();
    module.line(&format!(
        "  return {delegate}(events, displayName, {{ {} }})",
        fields.join(", ")
    ));
    module.line("}");
}

pub(super) struct PullStream {
    pub name: &'static str,
    pub event: &'static str,
    pub chunk: &'static str,
    pub runtime: &'static str,
    pub task: &'static str,
    pub effect: &'static str,
}

impl PullStream {
    pub fn emit(self, module: &mut Module) {
        let Self {
            name,
            event,
            chunk,
            runtime,
            task,
            effect,
        } = self;
        module.line(&format!(
            "export async function* {name}(events: AsyncIterable<{event}>): AsyncGenerator<{chunk}> {{"
        ));
        module.line("  const iterator = events[Symbol.asyncIterator]()");
        module.line("  let done = false");
        module.line("  try {");
        module.line(&format!(
            "    yield* {runtime}().run<AsyncIterable<{chunk}>>({}, {{}}, {{",
            super::super::quote(task)
        ));
        module.line(&format!(
            "      callbacks: new Map([[{}, async () => {{",
            super::super::quote(effect)
        ));
        module.line("        const result = await iterator.next()");
        module.line("        if (result.done) done = true");
        module.line("        return done ? null : result.value");
        module.line("      }]]),");
        module.line("    }, undefined, true)");
        module.line("  } finally {");
        module.line("    if (!done) await iterator.return?.()");
        module.line("  }");
        module.line("}");
    }
}
