// Load with NODE_OPTIONS=--import=./scripts/perf/p1-server-control.mts.
// The unmerged server still imports dispatchToolCall. Substitute only the
// core tools export in memory to measure the proposed consumer wiring with
// p3's unmodified cold catalog, server, transport and equality checks.
import { registerHooks } from 'node:module'

const tools = new URL('../../packages/core/dist/tools.js', import.meta.url).href
registerHooks({
  load(url, context, next) {
    if (url !== tools) return next(url, context)
    const original = JSON.stringify(tools + '?unwrapped')
    return { shortCircuit: true, format: 'module', source: `
      export * from ${original}
      import { dispatchToolCall as dispatch } from ${original}
      const prepare = dispatch[Symbol.for('@alvin0/ai-agent-sdk/prepare-server-tool')]
      const servers = new WeakMap()
      export function dispatchToolCall({ call, signal, position, ...config }) {
        let server = servers.get(config.catalog)
        if (!server || server.timeout !== config.defaultTimeoutMs || server.teardown !== config.teardownTimeoutMs ||
            server.approvals !== config.approvals || server.interceptors !== config.interceptors) {
          server = { timeout: config.defaultTimeoutMs, teardown: config.teardownTimeoutMs,
            approvals: config.approvals, interceptors: config.interceptors, invoke: prepare(config) }
          servers.set(config.catalog, server)
        }
        return server.invoke(call, signal)
      }
    ` }
  },
})
