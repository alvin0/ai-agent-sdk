import { installProviderPlugin } from '../../packages/core/src/runtime/registry-plugin.ts'
import type { ModelAdapter } from '../../packages/core/src/contract/adapter.ts'
import type { PluginInstallationHost } from '../../packages/core/src/runtime/registry-plugin.ts'

export function pluginTrace(kind: string): unknown[][] {
  const trace: unknown[][] = []
  const adapters = new Map()
  const plugins = new Map()
  const middleware: PluginInstallationHost['middleware'] = []
  const adapter = {} as ModelAdapter
  const host: PluginInstallationHost = {
    adapters, plugins, middleware,
    prepareRoutes(routes) {
      trace.push(['prepare', ...routes])
      if (kind === 'invalid-commit' && trace.filter(row => row[0] === 'prepare').length === 2) {
        throw new Error('invalid')
      }
      return routes.map(id => ({
        provider: { id, name: id }, adapter,
        retryPolicy: { mode: 'always', initialDelayMs: 1, maxDelayMs: 1, jitterRatio: 0 },
      }))
    },
    emitAdaptersUpdated() { trace.push(['updated', ...adapters.keys()]) },
  }
  try {
    const dispose = installProviderPlugin({
      id: 'fixture', displayName: 'Fixture',
      setup(registrar) {
        trace.push(['setup'])
        const first = registrar.registerAdapter(['first'], adapter)
        if (kind === 'duplicate') registrar.registerAdapter(['first'], adapter)
        if (kind === 'stage-replace-dispose') {
          first.replace(['second'])
          registrar.registerAdapter(['third'], adapter)()
        }
        registrar.use((_options, next) => next())
        return () => {
          trace.push(['cleanup'])
          if (kind === 'cleanup-failure') throw new Error('cleanup')
        }
      },
    }, host)
    trace.push(['installed', ...adapters.keys(), middleware.length, dispose.pluginId])
    dispose()
    dispose()
  } catch (error) {
    const failure = error as Error & { code: string; cause?: Error }
    trace.push(['error', failure.code, failure.message, failure.cause?.message ?? null])
  }
  trace.push(['final', adapters.size, middleware.length, plugins.size])
  return trace
}
