import assert from 'node:assert/strict'
import { runPackedProtocolFixture } from './fixture.mjs'
import { translateChatCompletionsStream } from '@alvin0/ai-agent-sdk-protocol-openai-chat-completions'

const savedBuffer = globalThis.Buffer
const savedProcess = globalThis.process
try {
  globalThis.Buffer = undefined
  globalThis.process = undefined
  assert.deepEqual(await runPackedProtocolFixture(), {
    protocol: 'openai-chat-completions',
    model: 'packed-model',
    inputTokens: 6,
    outputTokens: 2,
    totalTokens: 12,
    buffer: 'undefined',
    process: 'undefined',
  })
  await assertAccessorBeforeStreamAllocation()
} finally {
  globalThis.Buffer = savedBuffer
  globalThis.process = savedProcess
}
console.log('standards:pass')

async function assertAccessorBeforeStreamAllocation() {
  const register = FinalizationRegistry.prototype.register
  const failure = new Error('jsonOutput getter failed')
  const reads = []
  const options = {
    get thinkTags() { reads.push('thinkTags'); return true },
    get model() { reads.push('model'); return undefined },
    get jsonOutput() { reads.push('jsonOutput'); throw failure },
  }
  async function* frames() { yield { data: 'unused' } }
  try {
    FinalizationRegistry.prototype.register = () => { throw new Error('stream allocated before options were read') }
    const stream = translateChatCompletionsStream(frames(), 'Packed', options)
    await assert.rejects(stream.next(), error => error === failure)
    assert.deepEqual(reads, ['thinkTags', 'model', 'jsonOutput'])
  } finally {
    FinalizationRegistry.prototype.register = register
  }
}
