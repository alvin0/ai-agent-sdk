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
  const requested = Uint8Array.of(2, 1, 1, 2, 2, 1)
  assert.deepEqual(binding.responsesRequestPlan(requested), Uint8Array.of(0, 0, 0, 1, 0, 0, 1))
  const stream = using(binding.ResponsesStream, [true], state => {
    assert.throws(() => state.open(9))
    const reasoning = state.open(1)
    assert.equal(reasoning, 0)
    const first = state.reasoningDelta(reasoning, 1)
    const second = state.reasoningDone(reasoning, 1)
    const text = state.open(0)
    state.finishText(true)
    return [reasoning, first, second, text, state.complete(), state.recoverText()]
  })
  return {
    stream,
    outputFormat: binding.responsesOutputFormat(true, false),
    content: binding.responsesReplayContent(3),
    summary: binding.responsesReplaySummary(5),
    uncached: binding.responsesUncachedInput(20, 5, 3),
  }
}

function chatTrace(binding) {
  const stream = using(binding.ChatStreamPolicy, [], state => {
    const choices = [2, 1, 2].map(choice => state.followChoice(choice))
    assert.deepEqual(choices, [true, false, true])
    const blocks = [state.nextBlock(), state.nextBlock()]
    state.finish('length')
    return { choices, blocks, finish: state.finishKind }
  })
  const thinkText = '<think>\ud800</think>\r\n\udc00'
  const thinkUnits = Uint16Array.from(thinkText, unit => unit.charCodeAt(0))
  const think = binding.chatThinkPlan(thinkUnits, 0, false)
  assert.deepEqual(think, Uint32Array.of(4, 19, 7, 8, 18, 19))
  assert.deepEqual(binding.chatThinkPlan(thinkUnits, 0, true), Uint32Array.of(0, 19, 0, 0, 0, 19))
  if (binding.chatThinkPlanText) assert.deepEqual(binding.chatThinkPlanText(thinkText, 0, false), think)
  return {
    stream,
    messages: binding.chatMessagePlan(Uint8Array.of(1, 2, 4, 1), false),
    think,
    tools: binding.chatToolOrder(Float64Array.of(3, 1, 0, 1)),
  }
}

function anthropicTrace(binding) {
  const stream = using(binding.AnthropicStream, [true], state => {
    const initial = state.nativeOwner(11)
    assert.throws(() => state.opened(9))
    state.opened(0)
    state.opened(1, 11)
    const owner = state.nativeOwner(11)
    assert.equal(owner, 1)
    const nativeSlot = state.nextNative(0)
    const closed = state.close(0, true)
    return {
      initial, owner, nativeSlot, closed, recover: state.canRecoverJson(true), finish: state.finish(1),
    }
  })
  const history = using(binding.AnthropicRequest, [], state => {
    const starts = [0, 0, 1].map(role => state.accept(role))
    return { starts, cacheGroup: state.cacheGroup() }
  })
  return { stream, history, budget: binding.anthropicThinkingBudget(1024, 4096) }
}

function geminiTrace(binding) {
  const requested = Uint8Array.of(2, 1, 1, 2, 2, 1)
  assert.deepEqual(binding.geminiRequestPlan(requested), Uint8Array.of(0, 0, 0, 1, 0, 0, 1))
  const stream = using(binding.GeminiStream, [], state => {
    const index = state.nextIndex()
    state.openNumber(15, index)
    state.openOther(44, state.nextIndex())
    const numeric = state.getNumber(15)
    const other = state.getOther(44)
    state.closeNumber(15)
    state.closeOther(44)
    const empty = [state.getNumber(15), state.getOther(44)]
    state.observeToolCall()
    const finish = state.finish('completed')
    assert.equal(finish, 3)
    return { numeric, other, empty, finish }
  })
  return {
    stream,
    step: binding.geminiStepKind('thought'),
    delta: binding.geminiDeltaAction(1, 'text'),
    replay: binding.geminiReplayAction(true, 'text'),
  }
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
