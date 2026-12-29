import { runCoreCapabilityAsync } from '../../platform/capability-operation.ts'
import { plainData } from './plain.ts'
import { captureCatalogModel } from './catalog-window.ts'
import { AgentSdkError, ModelError } from '../../errors/index.ts'
import { getProviderSelection, type RustRuntime } from '../rust-runtime/index.ts'
import { createRustHost, runRustTask } from './index.ts'
import { RedirectError } from './host.ts'
import { providerHttpAdapter } from './http-adapter.ts'
import { callSyncEffect } from './policy.ts'

type Selection = NonNullable<ReturnType<typeof getProviderSelection>>
type Fault = { type: string; message: string; code: string }
type Effects = Record<string, (payload: unknown) => unknown>
type Extensions = {
  family: object
  stream(plan: unknown, host: object, taskOptions: object): AsyncIterable<unknown>
  sseChunk: unknown
  SseDecoder: unknown
}

function familyPolicy(runtime: RustRuntime) {
  return (operation: string, input: unknown, effects: Effects, custom?: (fault: Fault) => unknown) => {
    if (operation === 'jsonMedia') {
      const [value] = input as unknown[]
      if (value != null && typeof value !== 'string') throw new TypeError('contentType?.split is not a function')
    }
    return callSyncEffect<unknown, unknown, Fault>(runtime.providerHttpPolicy, operation, input,
      (kind, payload) => effects[kind]!(payload), fault => {
        switch (fault.type) {
          case 'TypeError': return new TypeError(fault.message)
          case 'RangeError': return new RangeError(fault.message)
          case 'TimeoutError': return new DOMException(fault.message, fault.type)
          case 'AgentSdkError': return new AgentSdkError(fault.message, fault.code)
          case 'ModelError': return new ModelError(fault.message, fault.code)
          default: return custom?.(fault)
        }
      })
  }
}

/** The selection owns the bridge. A runtime switch never changes an already issued adapter. */
function install(selection: Selection) {
  const runtime = selection.binding
  const hooks = { AgentSdkError, ModelError, RedirectError, createRustHost, runRustTask }
  const extensions = runtime.coreJsGlue('providerHttpExtensions', [selection, hooks]) as Extensions
  const glue = runtime.providerHttpJsBridge
  const prepared = () => {
    if (runtime.PreparedProviderBody) return runtime.PreparedProviderBody.create()
    throw new ModelError('The provider-http package requires the core Rust runtime with prepared bodies', 'TRANSPORT')
  }
  const adapter = providerHttpAdapter(glue, prepared, packet =>
    extensions.stream(packet.plan, packet.host, packet.taskOptions))
  const family = { policy: familyPolicy(runtime), ...extensions.family }
  const bridge = { ...extensions, family, glue, prepared, adapter, runCoreCapabilityAsync, plainData,
    catalog: captureCatalogModel, policy: runtime.providerHttpPolicy, copilot: true }
  Object.assign(selection, { providerBridge: bridge })
  return bridge
}

export function installProviderHttpBridge(adapter: object): void {
  Object.defineProperty(adapter, Symbol.for('@alvin0/ai-agent-sdk/provider-http-bridge'), {
    get() {
      const selection = getProviderSelection()
      if (typeof selection?.binding.providerHttp !== 'function') return undefined
      return selection.providerBridge ?? install(selection)
    },
  })
}
