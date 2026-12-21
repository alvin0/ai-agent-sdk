import './support/rust-runtime/a2a.ts'
import './support/rust-runtime/mcp.ts'
import '../packages/core/dist-node/index.js'
import * as coreDist from '../packages/core/dist/internal/rust-runtime/index.js'
import * as coreSource from '../packages/core/src/internal/rust-runtime/index.ts'
// Source-level codec tests use the binding selected by each Node package entry.
import '../packages/protocol-responses/dist-node/index.js'
import * as responsesDist from '../packages/protocol-responses/dist/internal/rust-runtime/index.js'
import * as responsesSource from '../packages/protocol-responses/src/internal/rust-runtime.ts'
import '../packages/protocol-openai-chat-completions/dist-node/index.js'
import * as chatDist from '../packages/protocol-openai-chat-completions/dist/internal/rust-runtime/index.js'
import * as chatSource from '../packages/protocol-openai-chat-completions/src/internal/rust-runtime.ts'
import '../packages/protocol-anthropic-messages/dist-node/index.js'
import * as anthropicDist from '../packages/protocol-anthropic-messages/dist/internal/rust-runtime/index.js'
import * as anthropicSource from '../packages/protocol-anthropic-messages/src/internal/rust-runtime.ts'
import '../packages/protocol-gemini-interactions/dist-node/index.js'
import * as geminiDist from '../packages/protocol-gemini-interactions/dist/internal/rust-runtime/index.js'
import * as geminiSource from '../packages/protocol-gemini-interactions/src/internal/rust-runtime.ts'

function install<Binding>(
  protocol: string,
  dist: { rustRuntimeBackend(): 'native' | 'wasm' | undefined; getWireRuntime(): Binding | undefined },
  source: { installRustRuntime(backend: 'native' | 'wasm', binding: NoInfer<Binding>): boolean },
): void {
  const backend = dist.rustRuntimeBackend()
  const binding = dist.getWireRuntime()
  if (backend === undefined || binding === undefined || !source.installRustRuntime(backend, binding)) {
    throw new Error('The ' + protocol + ' tests require built Rust artifacts.')
  }
}

install('responses', responsesDist, responsesSource)
install('openai-chat-completions', chatDist, chatSource)
install('anthropic-messages', anthropicDist, anthropicSource)
install('gemini-interactions', geminiDist, geminiSource)

const coreBackend = coreDist.rustRuntimeBackend()
const coreBinding = coreDist.getRustRuntime()
if (coreBackend === undefined || coreBinding === undefined) {
  throw new Error('The Core runtime tests require built Rust artifacts.')
}
coreSource.installRustRuntime(coreBackend, coreBinding)
