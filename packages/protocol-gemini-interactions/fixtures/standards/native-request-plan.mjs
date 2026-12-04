import assert from 'node:assert/strict'
import {
  geminiInteractionsProtocol,
  serializeGeminiInteractionsRequest,
} from '@alvin0/ai-agent-sdk-protocol-gemini-interactions'
import { hasVerifiedNativePlanner, rustRuntimeBackend } from './wire-binding.mjs'

assert.equal(rustRuntimeBackend(), 'native')
assert.equal(hasVerifiedNativePlanner(), true)

const text = text => ({ type: 'text', text })
const first = [text('first'), text('first detail')]
const second = [text('second'), text('second detail')]
const previousLength = Object.getOwnPropertyDescriptor(Uint8Array.prototype, 'length')
let roleReads = 0
let lengthReads = 0
const messages = [
  { role: 'assistant', content: first },
  {
    get role() {
      if (roleReads++ === 0) {
        Object.defineProperty(Uint8Array.prototype, 'length', {
          configurable: true,
          get() {
            lengthReads++
            throw new Error('Native Gemini read the typed-array prototype length getter')
          },
        })
      }
      return 'assistant'
    },
    content: second,
  },
]

let input
try {
  const body = serializeGeminiInteractionsRequest({
    options: { provider: 'gemini', model: 'packed-model', messages },
    maxTokens: 100,
  }, geminiInteractionsProtocol.defaultDialect)
  input = body.input
} finally {
  if (previousLength === undefined) delete Uint8Array.prototype.length
  else Object.defineProperty(Uint8Array.prototype, 'length', previousLength)
}

assert.equal(lengthReads, 0)
assert.deepEqual(input, [
  { type: 'model_output', content: first },
  { type: 'model_output', content: second },
])
