import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import test from 'node:test'
import { pathToFileURL } from 'node:url'
import { wireExports } from './wire-exports.mjs'

const nativeFile = process.env.SDK_RUST_BINDINGS_NATIVE ?? process.argv[2]
const cargoTargetDir = process.env.SDK_RUST_WIRE_TARGET ?? process.argv[3]
assert(nativeFile && cargoTargetDir, 'Expected native addon path and Cargo target directory')
const native = createRequire(import.meta.url)(resolve(nativeFile))
const wasmSetup = new Set(['default', 'initSync'])

async function loadWasm(protocol) {
  const directory = resolve(cargoTargetDir, `sdk-wasm-protocol-${protocol}`)
  const wasm = await import(pathToFileURL(resolve(directory, 'sdk.js')).href)
  const bytes = await readFile(resolve(directory, 'sdk_bg.wasm'))
  wasm.initSync({ module: new WebAssembly.Module(bytes) })
  return wasm
}

function using(State, args, exercise) {
  const state = new State(...args)
  try {
    return exercise(state)
  } finally {
    state.free?.()
  }
}

function responsesTrace(binding) {
  const { defaultDialect, endpointPath } = JSON.parse(binding.responsesMetadata())
  assert.equal(endpointPath, '/responses')
  const request = JSON.stringify({ options: { model: 'fixture-model', messages: [] } })
  const serialized = JSON.parse(binding.responsesSerialize(request, JSON.stringify(defaultDialect)))
  assert.equal(serialized.value.model, 'fixture-model')
  const trace = using(binding.ResponsesTranslator, ['Fixture'], state => {
    const push = value => JSON.parse(state.push(undefined, JSON.stringify(value))).value
    return [
      push({ type: 'response.output_item.added', item: { type: 'message', id: 'fixture' } }),
      push({ type: 'response.output_text.delta', item_id: 'fixture', delta: 'answer' }),
      push({ type: 'response.completed' }),
      JSON.parse(state.finish()),
    ]
  })
  assert.deepEqual(trace[0].chunks, [{ type: 'block-start', index: 0, blockType: 'text' }])
  assert.equal(trace[2].terminal, true)
  return { defaultDialect, serialized, trace }
}

function chatTrace(binding) {
  const { value: dialect } = JSON.parse(binding.chatOperation('metadata', 'null'))
  const request = JSON.stringify({ options: { model: 'fixture-model', messages: [] } })
  const serialized = JSON.parse(binding.chatSerialize(request, JSON.stringify(dialect)))
  assert.equal(serialized.model, 'fixture-model')
  const projected = JSON.parse(binding.chatProject(JSON.stringify({
    options: { model: 'fixture-model', messages: [] }, textSlots: [[0, 'assistant', null]],
  }), JSON.stringify(dialect)))
  assert.deepEqual(projected.messages, [{ role: 'assistant', content: 0 }])
  const utf8 = new TextEncoder()
  const slots = (tags, payload = []) => using(binding.ChatSlotPlan, [request, JSON.stringify(dialect)], plan => {
    const text = JSON.stringify(payload)
    const shape = String.fromCharCode(...tags)
    return plan.bodyText ? plan.bodyText(shape, text) : new TextDecoder().decode(plan.body(shape, utf8.encode(text)))
  })
  assert.equal(slots([1], ['content']), binding.chatSerialize(JSON.stringify({
    options: { model: 'fixture-model', messages: [{ role: 'user', content: [{ type: 'text', text: 'content' }] }] },
  }), JSON.stringify(dialect)))
  assert.match(slots([1], [42]), /^!/)
  assert.match(slots([0]), /^!/)
  assert.match(slots([4], ['incomplete']), /^!/)
  assert.match(slots([1], ['valid', 'extra']), /^!/)
  const trace = using(binding.ChatTranslator, ['Fixture', '{"model":"fixture-model"}'], state => {
    const push = value => JSON.parse(state.push(JSON.stringify(value))).value.chunks
    return [
      push({ choices: [{ index: 7, delta: { content: '<think>\ud800</think>\r\n\udc00' } }] }),
      push({ choices: [{ index: 0, finish_reason: 'length' }, { index: 7, finish_reason: 'stop' }] }),
      push({ usage: { prompt_tokens: 4, completion_tokens: 1, prompt_tokens_details: { cached_tokens: 2 } } }),
      JSON.parse(state.finish()).value.chunks,
    ]
  })
  assert.deepEqual(trace[0].map(chunk => chunk.text), [undefined, '\ud800', undefined, '\udc00'])
  assert.deepEqual(trace[3], [
    { type: 'usage', usage: { inputTokens: 2, outputTokens: 1, cacheReadTokens: 2 } },
    { type: 'finish', reason: { kind: 'stop' }, replayState: { response: { protocol: 'openai-chat-completions' } } },
  ])
  return { dialect, serialized, trace }
}

function anthropicTrace(binding) {
  const { defaultDialect, endpointPath } = JSON.parse(binding.anthropicMetadata())
  assert.equal(endpointPath, '/v1/messages')
  const request = JSON.stringify({ options: { model: 'fixture-model', messages: [] } })
  const serialized = JSON.parse(binding.anthropicSerialize(request, JSON.stringify(defaultDialect)))
  assert.equal(serialized.value.max_tokens, 8192)
  const headers = JSON.parse(binding.anthropicHeaders(JSON.stringify(defaultDialect)))
  assert.equal(headers.value['anthropic-version'], '2023-06-01')
  const trace = using(binding.AnthropicTranslator, ['Fixture'], state => {
    const push = value => JSON.parse(state.push(undefined, JSON.stringify(value))).value
    return [
      push({ type: 'content_block_start', index: 4, content_block: { type: 'text', text: 'answer' } }),
      push({ type: 'content_block_stop', index: 4 }),
      push({ type: 'message_stop' }),
      JSON.parse(state.finish()),
    ]
  })
  assert.deepEqual(trace[0].chunks, [{ type: 'block-start', index: 4, blockType: 'text' }])
  assert.equal(trace[2].terminal, true)
  return { defaultDialect, headers, serialized, trace }
}

function geminiTrace(binding) {
  const { defaultDialect, endpointPath } = JSON.parse(binding.geminiMetadata())
  assert.equal(endpointPath, '/interactions')
  const request = JSON.stringify({ options: { model: 'fixture-model', messages: [] } })
  const serialized = JSON.parse(binding.geminiSerialize(request, JSON.stringify(defaultDialect)))
  assert.equal(serialized.value.store, false)
  const trace = using(binding.GeminiTranslator, ['Fixture'], state => {
    const push = (event, value) => JSON.parse(state.push(event, JSON.stringify(value))).value
    return [
      push('step.start', { index: 4, step: { type: 'model_output' } }),
      push('step.delta', { index: 4, delta: { type: 'text', text: 'answer' } }),
      push('interaction.completed', {}),
      JSON.parse(state.finish()),
    ]
  })
  assert.deepEqual(trace[0].chunks, [{ type: 'block-start', index: 0, blockType: 'text' }])
  assert.equal(trace[2].terminal, true)
  return { defaultDialect, serialized, trace }
}

const traces = {
  responses: responsesTrace,
  'openai-chat-completions': chatTrace,
  'anthropic-messages': anthropicTrace,
  'gemini-interactions': geminiTrace,
}

for (const [protocol, names] of Object.entries(wireExports)) {
  test(`${protocol} WASM artifact contains only its wire codec and matches Native`, async () => {
    const wasm = await loadWasm(protocol)
    const exported = Object.keys(wasm).filter(name => !wasmSetup.has(name)).sort()
    assert.deepEqual(exported, [...names].sort())
    for (const name of names) assert.equal(typeof native[name], 'function', `Native export ${name}`)
    const trace = traces[protocol]
    assert.deepEqual(trace(wasm), trace(native))
  })
}
