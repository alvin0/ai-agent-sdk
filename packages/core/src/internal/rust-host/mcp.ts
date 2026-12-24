import { jsonDescriptorFacts } from '../../primitives/json-check.ts'
import { getRustRuntime } from '../rust-runtime/index.ts'
import { createRustHost } from './host.ts'
import { runRustTask } from './executor.ts'

export const MCP_SERVER_BRIDGE = Symbol.for('@alvin0/ai-agent-sdk/mcp-server-bridge')

function expose(runtime: NonNullable<ReturnType<typeof getRustRuntime>>, glue: unknown, frame: unknown,
  project: unknown) {
  type Tasks = { dispatch: unknown; run: unknown }
  let tasks: Tasks | undefined
  const load = () => tasks ??= runtime.coreJsGlue('hostHelpers',
    ['mcpServerBridge', [runtime], { createRustHost, runRustTask }]) as Tasks
  return { glue, frame, project, jsonDescriptorFacts,
    get dispatch() { return load().dispatch },
    get run() { return load().run },
  }
}

export function installMcpServerBridge(adapter: object): void {
  Object.defineProperty(adapter, MCP_SERVER_BRIDGE, {
    get() {
      const runtime = getRustRuntime()
      return runtime?.coreJsGlue('hostHelpers', ['mcpServer', [runtime], { expose }])
    },
  })
}
