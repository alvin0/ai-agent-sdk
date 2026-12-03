import type { WireRuntime as AnthropicRuntime } from
  '../../packages/protocol-anthropic-messages/src/internal/rust-runtime.js'
import type { WireRuntime as GeminiRuntime } from
  '../../packages/protocol-gemini-interactions/src/internal/rust-runtime.js'
import type { WireRuntime as ChatRuntime } from
  '../../packages/protocol-openai-chat-completions/src/internal/rust-runtime.js'
import type { WireRuntime as ResponsesRuntime } from
  '../../packages/protocol-responses/src/internal/rust-runtime.js'
import * as anthropic from '../../target/sdk-wasm-protocol-anthropic-messages/sdk.js'
import * as gemini from '../../target/sdk-wasm-protocol-gemini-interactions/sdk.js'
import * as chat from '../../target/sdk-wasm-protocol-openai-chat-completions/sdk.js'
import * as responses from '../../target/sdk-wasm-protocol-responses/sdk.js'

export const wasmAnthropic: AnthropicRuntime = anthropic
export const wasmGemini: GeminiRuntime = gemini
export const wasmChat: ChatRuntime = chat
export const wasmResponses: ResponsesRuntime = responses
