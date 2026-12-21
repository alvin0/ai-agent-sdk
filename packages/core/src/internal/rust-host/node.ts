import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import { getRustRuntime } from '../rust-runtime/index.ts'
import { runRustTask } from './executor.ts'
import { createRustHost } from './host.ts'
import { runRustPolicy } from './policy.ts'

const NODE_PACKAGE_BRIDGE = Symbol.for('@alvin0/ai-agent-sdk/node-package-bridge')
const hooks = () => ({ runRustPolicy, createRustHost, runRustTask, AgentSdkError })

/** Installed at module load; the runtime is resolved when a node package asks for the bridge. */
export function installNodePackageBridge(adapter: object): void {
  Object.defineProperty(adapter, NODE_PACKAGE_BRIDGE, {
    value(packageName: string) {
      const runtime = getRustRuntime()
      if (!runtime?.nodePolicy || !runtime.nodeTask) {
        throw new Error(`The ${packageName} package requires the core Rust runtime`)
      }
      return runtime.coreJsGlue('hostHelpers', ['nodePackageBridge', [runtime], hooks()])
    },
  })
}
