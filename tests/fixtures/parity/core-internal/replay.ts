import {
  captureRuntimeLimits, captureSessionOptions, checkSessionSnapshot, resolveSessionCall,
} from '../../../../packages/core/src/internal/rust-host/agent-session-options.ts'
import type { AgentSessionOptions, AgentSessionSnapshot } from '../../../../packages/core/src/agent/define/session-contract.ts'
import {
  attachRuntimeSession, configureRuntimeSessionModel, releaseRuntimeSessionBinding,
  runtimeSessionConfiguration, streamPendingRuntimeSession, streamRuntimeSession,
} from '../../../../packages/core/src/internal/rust-host/agent-session-runtime-binding.ts'
import type { AgentSession } from '../../../../packages/core/src/agent/define/session.ts'
import { isJsonValue } from '../../../../packages/core/src/primitives/json.ts'
import { snapshotJsonValue } from '../../../../packages/core/src/primitives/json-snapshot.ts'

const limits = { maxDepth: 4, maxNodes: 30, maxBytes: 500, maxObjectFields: 12, maxArrayItems: 12, maxKeyBytes: 50 }

export function replay(operation: string, input: unknown): unknown {
  try {
    return { value: evaluate(operation, input) ?? null }
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return { error: { name: error.name, message: error.message } }
  }
}

function evaluate(operation: string, input: unknown): unknown {
  switch (operation) {
    case 'sessionLimits': return captureRuntimeLimits(input as Parameters<typeof captureRuntimeLimits>[0])
    case 'sessionOptions': {
      const options = captureSessionOptions(input as AgentSessionOptions)
      return { options, frozen: Object.isFrozen(options), toolsFrozen: Object.isFrozen(options.tools) }
    }
    case 'sessionModel': {
      const [definition, runtime, invocation] = input as Parameters<typeof resolveSessionCall>
      return resolveSessionCall(definition, runtime, invocation)
    }
    case 'sessionSnapshot': return checkSessionSnapshot(input as AgentSessionSnapshot, 'agent-a', 2)
    case 'sessionRuntimeBinding': {
      const session = {} as AgentSession
      const calls: unknown[] = []
      attachRuntimeSession(session, ((...args: unknown[]) => calls.push(['stream', ...args])) as never,
        ((...args: unknown[]) => calls.push(['pending', ...args])) as never, {
          compact: (() => calls.push(['compact'])) as never,
          onConfigure: () => calls.push(['configure', runtimeSessionConfiguration(session)?.memoryBindingId]),
        })
      const config = { provider: 'example', model: 'model-a', memory: { bindingId: 'store-a' }, oneShot: true }
      configureRuntimeSessionModel(session, config as never)
      streamRuntimeSession(session, 'hello', {}, 'follow up')
      streamPendingRuntimeSession(session, {})
      releaseRuntimeSessionBinding(session)
      return { calls, configuration: runtimeSessionConfiguration(session) }
    }
    case 'jsonSnapshot': {
      const value = snapshotJsonValue(input, limits)
      return { value, frozen: Object.isFrozen(value), nullPrototype: Object.getPrototypeOf(value) === null }
    }
    case 'isJsonValue': return isJsonValue(input)
    default: throw new Error('Unknown Core internal fixture operation')
  }
}

export const inputs = [
  { operation: 'sessionLimits', input: { maxTotalTokens: 'auto', finalizeSteps: 2 } },
  { operation: 'sessionLimits', input: { repeatToolWarningAt: 3, repeatToolLimit: 2 } },
  { operation: 'sessionOptions', input: { compaction: false, tools: [], trace: { label: 'a' }, historyLimits: {} } },
  { operation: 'sessionModel', input: [{ provider: 'base', model: 'base-model', contextWindow: 300, maxTokens: 10 },
    { provider: 'runtime', model: 'runtime-model', maxTokens: 20 }, { model: { model: 'override' }, maxTokens: 30 }] },
  { operation: 'sessionSnapshot', input: { version: 1, conversationId: 'c-1', agentId: 'agent-a',
    skills: { activated: [{ id: 'doc', provider: 'agent', source: 'local', resourceBase: { kind: 'opaque', value: 'x' } }] } } },
  { operation: 'sessionSnapshot', input: { version: 1, conversationId: 'c-1', agentId: 'agent-b' } },
  { operation: 'sessionRuntimeBinding', input: null },
  { operation: 'sessionModel', input: [{ provider: 'provider', model: 'model' }] },
  { operation: 'jsonSnapshot', input: { greeting: 'chào', content: [true, null, 14] } },
  { operation: 'isJsonValue', input: [{ true: false }, 3] },
] as const satisfies readonly { operation: string; input: unknown }[]
