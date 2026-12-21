import { jsonDescriptorFacts } from '../../primitives/json-check.ts'
import { getRustRuntime } from '../rust-runtime/index.ts'
import { createRustHost } from './host.ts'
import { runRustTask } from './executor.ts'

export const MCP_SERVER_BRIDGE = Symbol.for('@alvin0/ai-agent-sdk/mcp-server-bridge')
const hooks = () => ({ createRustHost, runRustTask })

/** Installed at module load; the bridge exists only while a runtime with MCP entry points is loaded. */
export function installMcpServerBridge(adapter: object): void {
  Object.defineProperty(adapter, MCP_SERVER_BRIDGE, {
    get() {
      const runtime = getRustRuntime()
      if (typeof runtime?.mcpDispatch !== 'function' || typeof runtime.mcpTask !== 'function') return undefined
      // Direct server frames only need sdkJsGlue. Construct the two task
      // callbacks lazily for consumers of dispatch or run. Each access still
      // captures the currently installed runtime, never a prior carrier.
      type Tasks = { dispatch: unknown; run: unknown }
      let tasks: Tasks | undefined
      const load = () => tasks ??= runtime.coreJsGlue('hostHelpers', ['mcpServerBridge', [runtime], hooks()]) as Tasks
      return {
        glue: runtime.sdkJsGlue,
        frame: runtime.mcpToolFrame,
        project: runtime.mcpToolProject,
        jsonDescriptorFacts,
        get dispatch() { return load().dispatch },
        get run() { return load().run },
      }
    },
  })
}
