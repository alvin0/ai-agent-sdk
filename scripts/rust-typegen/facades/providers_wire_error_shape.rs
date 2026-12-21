use super::super::{Module, quote};

pub(super) struct HttpErrors {
    pub code: &'static str,
    pub retry_after: &'static str,
    pub request_id: &'static str,
    pub parse: &'static str,
    pub http: &'static str,
    pub stream: &'static str,
    pub transport: &'static str,
    pub parsed_schema: super::super::Emitter,
    pub failure_schema: super::super::Emitter,
    pub parsed_type: &'static str,
    pub failure_type: &'static str,
    pub body_type: &'static str,
}

impl HttpErrors {
    pub fn emit(self, module: &mut Module) {
        let Self {
            code,
            retry_after,
            request_id,
            parse,
            http,
            stream,
            transport,
            parsed_schema,
            failure_schema,
            parsed_type,
            failure_type,
            body_type,
        } = self;
        module.line(&format!(
            "export function {code}(status: number, detail = ''): string {{"
        ));
        module.line("  return operation('errorCode', { status: String(status), detail })");
        module.line("}");
        module.line(&format!(
            "export function {retry_after}(value: string | null): number | undefined {{"
        ));
        module.line("  return operation<number | null>('retryAfter', { value, ...dateFacts(value) }) ?? undefined");
        module.line("}");
        module.line(&format!(
            "export function {request_id}(headers: Headers): ProviderRequestId | undefined {{"
        ));
        module.line("  const id = operation<string | null>('requestId', Object.fromEntries(headers))");
        module.line("  return id === null ? undefined : ProviderRequestId(id)");
        module.line("}");
        parsed_schema(module);
        module.line(&format!("export function {parse}(raw: string): {parsed_type} {{"));
        module.line(&format!(
            "  const {{ message, detail }} = operation<{parsed_type}>('parseError', raw)"
        ));
        module.line("  return { message, detail }");
        module.line("}");
        failure_schema(module);
        module.line(&format!(
            "export function {http}(failure: {failure_type}): ModelError {{"
        ));
        module.line("  const { body, status, displayName, headers, url } = failure");
        module.line("  return modelError(operation<WireError>('httpError', {");
        module.line("    body, status, displayName, headers: Object.fromEntries(headers),");
        module.line("    origin: url === undefined ? undefined : originOf(url),");
        module.line("    ...dateFacts(headers.get('retry-after')),");
        module.line("  }))");
        module.line("}");
        module.line(&format!(
            "export function {stream}(body: {body_type} | string, displayName: string): ModelError {{"
        ));
        module.line("  return modelError(operation<WireError>('streamError', { body, displayName }))");
        module.line("}");
        module.line(&format!(
            "export function {transport}(error: unknown, fallbackMessage: string): ModelError {{"
        ));
        module.line("  const { code, message } = operation<WireError>('transportError', {");
        module.line("    name: error instanceof Error ? error.name : undefined,");
        module.line("    message: error instanceof Error ? error.message : undefined,");
        module.line("    fallback: fallbackMessage,");
        module.line("  })");
        module.line("  return new ModelError(message, code, { cause: error })");
        module.line("}");
        module.line("function dateFacts(value: string | null): { parsedDate?: number; now?: number } {");
        module.line("  return value === null ? {} : { parsedDate: Date.parse(value.trim()), now: Date.now() }");
        module.line("}");
        module.line("function originOf(url: string): string {");
        module.line("  try { return new URL(url).origin } catch { return 'the endpoint' }");
        module.line("}");
    }
}

pub(super) struct TextTransducer {
    pub class: &'static str,
    pub operation: &'static str,
    pub output: &'static str,
    pub result_field: &'static str,
}

impl TextTransducer {
    pub fn emit(self, module: &mut Module) {
        let Self {
            class,
            operation,
            output,
            result_field,
        } = self;
        module.line(&format!("export class {class} {{"));
        module.line("  private state: unknown");
        module.line(&format!("  push(text: string): {output}[] {{"));
        module.line("    return this.read(text, false)");
        module.line("  }");
        module.line(&format!("  flush(): {output}[] {{"));
        module.line("    return this.read('', true)");
        module.line("  }");
        module.line(&format!("  private read(text: string, flush: boolean): {output}[] {{"));
        module.line(&format!(
            "    const result = operation<{{ state: unknown; {result_field}: {output}[] }}>({}, {{ state: this.state, text, flush }})",
            quote(operation)
        ));
        module.line("    this.state = result.state");
        module.line(&format!("    return result.{result_field}"));
        module.line("  }");
        module.line("}");
    }
}
