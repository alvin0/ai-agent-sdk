import '../../../packages/mcp/dist-node/runtime.js'
import * as mcpDist from '../../../packages/mcp/dist/internal/rust-runtime/index.js'
import * as mcpSource from '../../../packages/mcp/src/internal/rust-runtime/index.ts'

const mcpBackend = mcpDist.rustRuntimeBackend()
const mcpBinding = mcpDist.getMcpRuntime()
if (mcpBackend === undefined || mcpBinding === undefined) {
  throw new Error('The MCP tests require built Rust artifacts.')
}
mcpSource.installRustRuntime(mcpBackend, mcpBinding)
