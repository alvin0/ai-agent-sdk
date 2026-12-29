import type { ModelAdapter, PreparedAdapterCall } from "../../contract/adapter.ts"
import type { ModelInvocationContext } from "../../observation/report.ts"

/** Bind the resolved model to this adapter. Stream lookup stays live until dispatch. */
export async function prepareAdapter(adapter: ModelAdapter, provider: string, model: string, signal?: AbortSignal,
  context?: ModelInvocationContext): Promise<PreparedAdapterCall> {
  return {
    model: await adapter.resolveModel(provider, model, signal),
    stream: (options, invocation = context) => adapter.stream(options, invocation),
  }
}
