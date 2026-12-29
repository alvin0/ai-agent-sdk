import { openExchange } from './http-exchange.ts'
import type { ModelAdapter } from '../../contract/adapter.ts'
import type { PreparedProviderBody, RustTaskBindings } from '../rust-runtime/task.ts'
import type { RunRustTaskOptions } from './executor.ts'
import { waitForTimer, RedirectError, type RustHostOptions } from './host.ts'
import { ModelError, AgentSdkError } from '../../errors/index.ts'
import { forwardHttpStream, captureHttpOperation, captureHttpHeaders, awaitProviderEffect } from './http-effects.ts'

type Methods = {
  list: ModelAdapter['listModels']
  resolve: ModelAdapter['resolveModel']
  prepare: ModelAdapter['prepareCall']
  stream: ModelAdapter['stream']
}
type Stream = {
  plan: unknown
  host: RustHostOptions & { preparedBody?: PreparedProviderBody }
  taskOptions: RunRustTaskOptions
}
type Platform = (receiver: object, prototype: object, api: object) => Methods

/** Bind provider callbacks to the selected backend. Each prepared generation owns its wire cache. */
export function bindHttpAdapter(
  bridge: RustTaskBindings['providerHttpJsBridge'], prepared: () => PreparedProviderBody,
  iterate: (bridge: Stream) => AsyncIterable<unknown>,
) {
  const effects = {
    ModelError, AgentSdkError, captureHttpOperation, captureHttpHeaders, awaitProviderEffect,
    waitForTimer, RedirectError,
  }
  const api = {
    forward: forwardHttpStream, iterate, prepared,
    exchange: (hooks: object, config: Parameters<typeof openExchange>[2], pipeline: object) =>
      openExchange(bridge, hooks, config, pipeline),
    direct: (hooks: object) => bridge('preparedHttp', [effects], hooks),
    open: (args: unknown[], hooks: object) => bridge('open', args, hooks),
  }
  return (receiver: object, prototype: object, platform: object) => (platform as Platform)(receiver, prototype, api)
}
