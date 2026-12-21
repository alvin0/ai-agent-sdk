import type { ModelInvocationContext } from '@alvin0/ai-agent-sdk-core/provider'
import type { DecisionAdapter } from './adapter.ts'
import type { DecisionRequest } from './types.ts'

// Rust registers the exact target and a fallback for unregistered keys.
// Read each property once. Late adapter method replacement and the original
// receiver are observable, as is the user's own returned promise.
export function registerDecisionRoute(adapter: DecisionAdapter, provider: string, model: string,
  context: ModelInvocationContext | undefined, fallback: (provider: string, model: string) => void) {
  return (request: DecisionRequest, invocation = context) => {
    const key = request.provider
    const id = request.model
    if (key !== provider || id !== model || typeof key !== 'string' || typeof id !== 'string') fallback(key, id)
    return adapter.evaluate(request, invocation)
  }
}
