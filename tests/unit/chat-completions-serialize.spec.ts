/**
 * Property tests for the Chat Completions serializer.
 *
 * Feature: github-copilot-provider — Property 36, 39, 40.
 *
 * Inputs are generated from a SEEDED generator rather than `Math.random`, so a
 * failure reproduces from the printed seed instead of vanishing on rerun. The
 * repository carries no property-testing library, so the generators live here.
 */

import { describe, expect, it } from 'vitest'
import {
  MODEL_ERROR_CODES,
  ModelError,
  ReasoningEffortId,
  ToolCallId,
  createAssistantMessage,
  createMessage,
  createToolResultMessage,
  createUserMessage,
} from '@alvin0/ai-agent-sdk-core'
import type {
  GenerateOptions,
  JsonObject,
  Message,
  ModelOutputFormat,
  ResolvedModelInfo,
  ToolSchema,
} from '@alvin0/ai-agent-sdk-core'
import type { ProtocolRequest } from '../../packages/protocol-openai-chat-completions/src/contract.ts'
import { serializeChatCompletionsBody, serializeChatCompletionsRequest } from '../../packages/protocol-openai-chat-completions/src/serialize.ts'
import {
  DEFAULT_DIALECT,
  type ChatCompletionsDialect,
} from '../../packages/protocol-openai-chat-completions/src/wire.ts'

// ---------------------------------------------------------------------------
// Seeded generation
// ---------------------------------------------------------------------------

/** Number of generated cases per property; the spec floor is 100. */
const RUNS = 120

/** mulberry32 — small, fast, and reproducible from a 32-bit seed. */
function rngOf(seed: number): () => number {
  let state = seed >>> 0
  return () => {
    state = (state + 0x6d2b79f5) >>> 0
    let t = state
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296
  }
}

type Rng = () => number

function intBelow(rng: Rng, bound: number): number {
  return Math.floor(rng() * bound)
}

function pick<T>(rng: Rng, values: readonly T[]): T {
  const value = values[intBelow(rng, values.length)]
  if (value === undefined) throw new Error('empty choice list')
  return value
}

function bool(rng: Rng): boolean {
  return rng() < 0.5
}

/** Text with newlines, quotes, and multi-byte characters — all wire-hostile. */
function text(rng: Rng): string {
  const words = ['hi', 'xin chào', 'line\nbreak', '"quoted"', 'emoji 🙂', 'tab\there', '22C']
  const count = 1 + intBelow(rng, 3)
  return Array.from({ length: count }, () => pick(rng, words)).join(' ')
}

// ---------------------------------------------------------------------------
// Request construction
// ---------------------------------------------------------------------------

const model: ResolvedModelInfo = {
  provider: 'test',
  id: 'test-model',
  name: 'test-model',
  inputModalities: ['text', 'image'],
}

/**
 * A `ProtocolRequest` around the parts the serializer reads.
 *
 * Built locally rather than through `tests/unit/fixtures.ts`: that helper
 * returns a `provider-http` `ProviderRequest`, and this package must stay
 * buildable and testable knowing only `core` (DD-10).
 */
function chatRequest(
  options: Omit<GenerateOptions, 'provider' | 'model'>,
  maxTokens = 4_096,
): ProtocolRequest {
  return {
    options: { ...options, provider: 'test', model: model.id },
    model,
    maxTokens,
  }
}

function systemMessage(body: string): Message {
  return createMessage({
    role: 'system',
    content: [{ type: 'text', text: body }],
    source: { kind: 'app', producer: 'test' },
  })
}

const TOOL: ToolSchema = {
  name: 'lookup',
  description: 'look something up',
  parameters: { type: 'object', properties: { q: { type: 'string' } }, additionalProperties: false },
}

// ---------------------------------------------------------------------------
// Wire inspection helpers
// ---------------------------------------------------------------------------

function keys(body: unknown): Record<string, unknown> {
  return body as Record<string, unknown>
}

function has(body: unknown, key: string): boolean {
  return Object.hasOwn(keys(body), key)
}

/** Every path holding `null` or `undefined`; a disabled flag must produce neither. */
function emptyValuePaths(value: unknown, path = 'body'): string[] {
  if (value === null || value === undefined) return [path]
  if (Array.isArray(value)) return value.flatMap((item, i) => emptyValuePaths(item, `${path}[${i}]`))
  if (typeof value === 'object') {
    return Object.entries(value as Record<string, unknown>)
      .flatMap(([key, child]) => emptyValuePaths(child, `${path}.${key}`))
  }
  return []
}

// ---------------------------------------------------------------------------
// Property 36
// ---------------------------------------------------------------------------

/** One generated conversation turn, plus the wire messages it must become. */
type Turn =
  | { kind: 'system'; body: string }
  | { kind: 'user'; texts: string[] }
  | { kind: 'assistant'; texts: string[]; calls: { id: string; name: string; args: string }[] }
  | { kind: 'tool-result'; callId: string; body: string }

function generateTurns(rng: Rng): Turn[] {
  const count = 1 + intBelow(rng, 5)
  const turns: Turn[] = []
  for (let i = 0; i < count; i += 1) {
    switch (pick(rng, ['system', 'user', 'assistant', 'assistant', 'tool-result'] as const)) {
      case 'system': {
        turns.push({ kind: 'system', body: text(rng) })
        break
      }
      case 'user': {
        turns.push({
          kind: 'user',
          texts: Array.from({ length: 1 + intBelow(rng, 2) }, () => text(rng)),
        })
        break
      }
      case 'assistant': {
        const calls = Array.from({ length: intBelow(rng, 3) }, (_unused, index) => ({
          id: `call_${String(i)}_${String(index)}`,
          name: pick(rng, ['lookup', 'weather'] as const),
          // Deliberately unnormalized JSON: the serializer must replay it verbatim.
          args: `{ "q":  ${JSON.stringify(text(rng))}, "n": 1.50 }`,
        }))
        turns.push({
          kind: 'assistant',
          texts: Array.from({ length: intBelow(rng, 2) }, () => text(rng)),
          calls,
        })
        break
      }
      default: {
        turns.push({ kind: 'tool-result', callId: `call_r_${String(i)}`, body: text(rng) })
        break
      }
    }
  }
  return turns
}

function messagesOf(turns: readonly Turn[]): Message[] {
  return turns.map(turn => {
    switch (turn.kind) {
      case 'system':
        return systemMessage(turn.body)
      case 'user':
        return createUserMessage({
          content: turn.texts.map(body => ({ type: 'text' as const, text: body })),
          source: { kind: 'user' },
        })
      case 'assistant':
        return createAssistantMessage({
          content: [
            ...turn.texts.map(body => ({ type: 'text' as const, text: body })),
            ...turn.calls.map(call => ({
              type: 'tool-call' as const,
              id: ToolCallId(call.id),
              name: call.name,
              arguments: call.args,
            })),
          ],
          source: { provider: 'test', model: model.id },
        })
      default:
        return createToolResultMessage({
          callId: ToolCallId(turn.callId),
          content: [{ type: 'text', text: turn.body }],
          isError: false,
        })
    }
  })
}

/** The wire messages the turns must project onto, derived from the turns alone. */
function expectedMessages(
  turns: readonly Turn[],
  system: string | undefined,
  systemRole: 'system' | 'developer',
): unknown[] {
  const systemTexts = [
    ...system === undefined ? [] : [system],
    ...turns.flatMap(turn => turn.kind === 'system' && turn.body.length > 0 ? [turn.body] : []),
  ]
  const out: unknown[] = []
  if (systemTexts.length > 0) {
    out.push({ role: systemRole, content: systemTexts.join('\n\n') })
  }
  for (const turn of turns) {
    switch (turn.kind) {
      case 'system':
        break
      case 'user': {
        out.push({ role: 'user', content: turn.texts.join('\n') })
        break
      }
      case 'assistant': {
        const spoken = turn.texts.join('\n')
        if (spoken.length === 0 && turn.calls.length === 0) break
        out.push({
          role: 'assistant',
          ...spoken.length === 0 ? {} : { content: spoken },
          ...turn.calls.length === 0 ? {} : {
            tool_calls: turn.calls.map(call => ({
              id: call.id,
              type: 'function',
              function: { name: call.name, arguments: call.args },
            })),
          },
        })
        break
      }
      default: {
        out.push({ role: 'tool', tool_call_id: turn.callId, content: turn.body })
        break
      }
    }
  }
  return out
}

describe('Feature: github-copilot-provider, Property 36: Dịch request Chat Completions đầy đủ và đúng vai', () => {
  it('carries every message in order and role, with the dialect-chosen system role, token cap, and sampling', () => {
    for (let seed = 1; seed <= RUNS; seed += 1) {
      const rng = rngOf(seed)
      const turns = generateTurns(rng)
      const system = bool(rng) ? text(rng) : undefined
      const temperature = bool(rng) ? Number((rng() * 2).toFixed(3)) : undefined
      const topP = bool(rng) ? Number(rng().toFixed(3)) : undefined
      const maxTokens = 16 + intBelow(rng, 8_000)
      const dialect: ChatCompletionsDialect = {
        ...DEFAULT_DIALECT,
        sampling: bool(rng),
        systemRole: pick(rng, ['system', 'developer'] as const),
        maxTokensField: pick(rng, ['max_tokens', 'max_completion_tokens', false] as const),
      }

      const body = serializeChatCompletionsRequest(
        chatRequest({
          messages: messagesOf(turns),
          ...system === undefined ? {} : { system },
          ...temperature === undefined ? {} : { temperature },
          ...topP === undefined ? {} : { topP },
        }, maxTokens),
        dialect,
      )
      const trace = `seed ${String(seed)}`

      expect(body.messages, trace).toEqual(expectedMessages(turns, system, dialect.systemRole))
      expect(body.model, trace).toBe(model.id)
      expect(body.stream, trace).toBe(true)

      // The cap lands in exactly the field the dialect names, and nowhere else.
      for (const field of ['max_tokens', 'max_completion_tokens'] as const) {
        if (dialect.maxTokensField === field) expect(body[field], trace).toBe(maxTokens)
        else expect(has(body, field), `${trace} ${field}`).toBe(false)
      }

      const sampled = dialect.sampling
      expect(has(body, 'temperature'), trace).toBe(sampled && temperature !== undefined)
      expect(has(body, 'top_p'), trace).toBe(sampled && topP !== undefined)
      if (sampled && temperature !== undefined) expect(body.temperature, trace).toBe(temperature)
      if (sampled && topP !== undefined) expect(body.top_p, trace).toBe(topP)
    }
  })

  it('replays prior tool-call arguments byte-for-byte rather than re-encoding them', () => {
    // A `JSON.parse`/`JSON.stringify` round-trip reorders keys and renormalizes
    // `1.50` to `1.5`; some models read that exact string as their own context.
    const args = '{ "b": 1.50,\n  "a": "x" }'
    const body = serializeChatCompletionsRequest(chatRequest({
      messages: [createAssistantMessage({
        content: [{ type: 'tool-call', id: ToolCallId('call_1'), name: 'lookup', arguments: args }],
        source: { provider: 'test', model: model.id },
      })],
    }), DEFAULT_DIALECT)
    expect(body.messages[0]).toEqual({
      role: 'assistant',
      tool_calls: [{ id: 'call_1', type: 'function', function: { name: 'lookup', arguments: args } }],
    })
  })
})

// ---------------------------------------------------------------------------
// Property 39
// ---------------------------------------------------------------------------

function generateSchema(rng: Rng): JsonObject {
  const names = Array.from({ length: 1 + intBelow(rng, 3) }, (_unused, i) => `f${String(i)}_${String(intBelow(rng, 99))}`)
  return {
    type: 'object',
    properties: Object.fromEntries(names.map(name => [
      name,
      { type: pick(rng, ['string', 'number', 'boolean'] as const) },
    ])),
    required: names,
    additionalProperties: false,
  }
}

describe('Feature: github-copilot-provider, Property 39: Structured output theo trạng thái dialect', () => {
  it('sends the exact schema when the flag is on and omits response_format when it is off', () => {
    for (let seed = 1; seed <= RUNS; seed += 1) {
      const rng = rngOf(seed + 5_000)
      const schema = generateSchema(rng)
      const name = `answer_${String(intBelow(rng, 999))}`
      const format: ModelOutputFormat = { type: 'json_schema', name, schema }
      const state = pick(rng, ['json-schema', 'json-object', false] as const)
      const request = chatRequest({ messages: [createUserMessage({
        content: [{ type: 'text', text: text(rng) }],
        source: { kind: 'user' },
      })], outputFormat: format })
      const dialect: ChatCompletionsDialect = { ...DEFAULT_DIALECT, structuredOutputs: state }
      const trace = `seed ${String(seed)} state ${String(state)}`

      if (state === 'json-schema') {
        const body = serializeChatCompletionsRequest(request, dialect)
        expect(body.response_format, trace).toEqual({
          type: 'json_schema',
          json_schema: { name, schema, strict: true },
        })
        continue
      }

      if (state === 'json-object') {
        // JSON mode without a schema: valid JSON is guaranteed, this shape is not,
        // so the schema must not travel under a key the endpoint would ignore.
        const body = serializeChatCompletionsRequest(request, dialect)
        expect(body.response_format, trace).toEqual({ type: 'json_object' })
        expect(JSON.stringify(body), trace).not.toContain(Object.keys(
          schema['properties'] as Record<string, unknown>,
        )[0])
        continue
      }

      // Flag off with a schema requested: the caller is about to `JSON.parse` the
      // answer, so this fails loudly instead of silently downgrading to free text.
      let thrown: unknown
      try {
        serializeChatCompletionsRequest(request, dialect)
      } catch (error) {
        thrown = error
      }
      expect(thrown, trace).toBeInstanceOf(ModelError)
      expect((thrown as ModelError).code, trace).toBe(MODEL_ERROR_CODES.INVALID_REQUEST)

      // And with no format requested at all, the key is simply absent.
      const plain = serializeChatCompletionsRequest(
        chatRequest({ messages: [createUserMessage({
          content: [{ type: 'text', text: 'hi' }],
          source: { kind: 'user' },
        })] }),
        dialect,
      )
      expect(has(plain, 'response_format'), trace).toBe(false)
    }
  })
})

// ---------------------------------------------------------------------------
// Property 40
// ---------------------------------------------------------------------------

describe('Feature: github-copilot-provider, Property 40: Cờ dialect tắt ⇒ trường vắng, một-một', () => {
  it('maps each flag one-to-one onto the presence of its wire field', () => {
    for (let seed = 1; seed <= RUNS; seed += 1) {
      const rng = rngOf(seed + 9_000)
      const promptCacheKey = bool(rng) ? `pc_${String(intBelow(rng, 999))}` : undefined
      const dialect: ChatCompletionsDialect = {
        sampling: bool(rng),
        maxTokensField: pick(rng, ['max_tokens', 'max_completion_tokens', false] as const),
        structuredOutputs: pick(rng, ['json-schema', 'json-object', false] as const),
        tools: bool(rng),
        parallelToolCalls: bool(rng),
        streamUsage: bool(rng),
        systemRole: pick(rng, ['system', 'developer'] as const),
        stop: bool(rng),
        seed: bool(rng),
        reasoningFormat: pick(rng, ['openai', 'deepseek', false] as const),
        reasoningReplay: pick(rng, ['auto', 'reasoning_content', 'reasoning', false] as const),
        ...promptCacheKey === undefined ? {} : { promptCacheKey },
        path: '/chat/completions',
      }

      // Every gated field is given a source, so absence can only come from a flag.
      const body = serializeChatCompletionsRequest(chatRequest({
        system: 'be terse',
        messages: [createUserMessage({
          content: [{ type: 'text', text: text(rng) }],
          source: { kind: 'user' },
        })],
        temperature: 0.4,
        topP: 0.9,
        stop: ['STOP'],
        reasoningEffort: ReasoningEffortId('medium'),
        tools: [TOOL],
        toolChoice: 'auto',
        // `text` rather than a schema: a schema with the flag off is a hard error
        // (Property 39), which would hide the presence/absence question here.
        outputFormat: { type: 'text' },
      }, 2_048), dialect)
      const trace = `seed ${String(seed)}`

      const expectations: readonly [string, boolean][] = [
        ['temperature', dialect.sampling],
        ['top_p', dialect.sampling],
        ['stop', dialect.stop],
        ['reasoning_effort', dialect.reasoningFormat !== false],
        ['thinking', dialect.reasoningFormat === 'deepseek'],
        ['stream_options', dialect.streamUsage],
        ['tools', dialect.tools],
        ['tool_choice', dialect.tools],
        // Only meaningful alongside `tools`, and older gateways reject the bare key.
        ['parallel_tool_calls', dialect.tools && dialect.parallelToolCalls],
        ['response_format', dialect.structuredOutputs !== false],
        ['prompt_cache_key', promptCacheKey !== undefined],
        ['max_tokens', dialect.maxTokensField === 'max_tokens'],
        ['max_completion_tokens', dialect.maxTokensField === 'max_completion_tokens'],
        // `seed` has no source in `GenerateOptions`, so the flag cannot make the
        // field appear. The invariant that matters is the other direction: no
        // fabricated default is ever sent. Same for `user`, `frequency_penalty`
        // and `presence_penalty`.
        ['seed', false],
        ['user', false],
        ['frequency_penalty', false],
        ['presence_penalty', false],
      ]
      for (const [field, present] of expectations) {
        expect(has(body, field), `${trace} ${field}`).toBe(present)
      }

      // Absent means absent: not `null`, not `undefined`, at any depth.
      expect(emptyValuePaths(body), trace).toEqual([])
      expect(body.messages[0], trace).toEqual({ role: dialect.systemRole, content: 'be terse' })
    }
  })
})

// ---------------------------------------------------------------------------
// reasoningFormat switch
// ---------------------------------------------------------------------------

describe('reasoningFormat: which field(s) carry effort, per endpoint family', () => {
  const request = (effort: string | undefined) => chatRequest({
    messages: [createUserMessage({
      content: [{ type: 'text', text: 'hi' }],
      source: { kind: 'user' },
    })],
    ...effort === undefined ? {} : { reasoningEffort: ReasoningEffortId(effort) },
  })

  it('"openai": sends reasoning_effort alone, value passed through verbatim', () => {
    const dialect: ChatCompletionsDialect = { ...DEFAULT_DIALECT, reasoningFormat: 'openai' }
    const body = serializeChatCompletionsRequest(request('xhigh'), dialect)
    expect(body.reasoning_effort).toBe('xhigh')
    expect(has(body, 'thinking')).toBe(false)
  })

  it('"deepseek": non-"off" effort sends thinking:enabled beside reasoning_effort', () => {
    const dialect: ChatCompletionsDialect = { ...DEFAULT_DIALECT, reasoningFormat: 'deepseek' }
    const body = serializeChatCompletionsRequest(request('high'), dialect)
    expect(body.reasoning_effort).toBe('high')
    expect(body.thinking).toEqual({ type: 'enabled' })
  })

  it('"deepseek": "off" sends thinking:disabled and omits reasoning_effort', () => {
    const dialect: ChatCompletionsDialect = { ...DEFAULT_DIALECT, reasoningFormat: 'deepseek' }
    const body = serializeChatCompletionsRequest(request('off'), dialect)
    expect(has(body, 'reasoning_effort')).toBe(false)
    expect(body.thinking).toEqual({ type: 'disabled' })
  })

  it('false: sends neither field, regardless of the effort the caller asked for', () => {
    const dialect: ChatCompletionsDialect = { ...DEFAULT_DIALECT, reasoningFormat: false }
    const body = serializeChatCompletionsRequest(request('high'), dialect)
    expect(has(body, 'reasoning_effort')).toBe(false)
    expect(has(body, 'thinking')).toBe(false)
  })

  it('no effort requested: sends neither field under any format', () => {
    for (const reasoningFormat of ['openai', 'deepseek', false] as const) {
      const dialect: ChatCompletionsDialect = { ...DEFAULT_DIALECT, reasoningFormat }
      const body = serializeChatCompletionsRequest(request(undefined), dialect)
      expect(has(body, 'reasoning_effort'), reasoningFormat as unknown as string).toBe(false)
      expect(has(body, 'thinking'), reasoningFormat as unknown as string).toBe(false)
    }
  })
})

it('keeps raw schema order, UTF-16 and changes made between serializations', () => {
  const properties = { z: { title: '🧪\uE000\uD800' }, 10: {}, 2: {} }
  const schema = { type: 'object', properties }
  const request = chatRequest({ messages: [], tools: [{ ...TOOL, parameters: schema }] })
  const first = serializeChatCompletionsRequest(request, DEFAULT_DIALECT)
  expect(JSON.stringify(first.tools?.[0]?.function.parameters)).toBe(JSON.stringify(schema))
  properties.z.title = 'updated'
  const second = serializeChatCompletionsRequest(request, DEFAULT_DIALECT)
  expect(JSON.stringify(second.tools?.[0]?.function.parameters)).toBe(JSON.stringify(schema))
  const original = first.tools?.[0]?.function.parameters
  expect(original).not.toBe(schema)
  expect(original).not.toBe(second.tools?.[0]?.function.parameters)
  expect(original?.['properties']).toBe(properties)
  expect(original).toEqual({ type: 'object', properties: { ...properties, z: { title: 'updated' } } })
})

it('reuses detached schema packets only for deeply frozen plain data', () => {
  const rule = { title: 'initial' }
  const parameters = Object.freeze({ type: 'object', properties: Object.freeze({ entry: rule }) })
  const tools = Object.freeze([Object.freeze({ ...TOOL, parameters })])
  const request = chatRequest({ messages: [], tools })
  const serialize = () => serializeChatCompletionsRequest(request, DEFAULT_DIALECT)
  expect(serialize().tools?.[0]?.function.parameters).toEqual(parameters)
  rule.title = 'changed'
  expect(serialize().tools?.[0]?.function.parameters).toEqual(parameters)
  Object.freeze(rule)
  const first = serialize()
  const next = serialize()
  expect(next.tools?.[0]?.function.parameters).toEqual(parameters)
  expect(next.tools).toEqual(first.tools)
  expect(next.tools).not.toBe(first.tools)
})

it('reattaches exact strings on each call and leaves old object results detached', () => {
  const message = createUserMessage({ content: [{ type: 'text', text: 'initial' }], source: { kind: 'user' } })
  const block = { type: 'text' as const, text: '\u0000slot0\uE000\uD800' }
  const request = chatRequest({ messages: [{ ...message, content: [block] }] })
  const first = serializeChatCompletionsRequest(request, DEFAULT_DIALECT)
  expect(first.messages).toEqual([{ role: 'user', content: block.text }])
  block.text = 'new text'
  const second = serializeChatCompletionsRequest(request, DEFAULT_DIALECT)
  expect(second.messages).toEqual([{ role: 'user', content: block.text }])
  expect(first.messages).not.toEqual(second.messages)
})

it('does not probe text or schema getters twice or alias a mutable schema', () => {
  let reads = 0
  const text = { type: 'text' as const, get text() { return String(++reads) } }
  const base = createUserMessage({ content: [{ type: 'text', text: 'base' }], source: { kind: 'user' } })
  const request = chatRequest({ messages: [{ ...base, content: [text] }] })
  expect(serializeChatCompletionsRequest(request, DEFAULT_DIALECT).messages).toEqual([{ role: 'user', content: '1' }])
  expect(JSON.parse(serializeChatCompletionsBody(request, DEFAULT_DIALECT)).messages).toEqual([{ role: 'user', content: '2' }])
  let schemaReads = 0
  const parameters = { type: 'object', get title() { return String(++schemaReads) } }
  const fresh = chatRequest({ messages: [base], tools: [{ ...TOOL, parameters }] })
  const first = serializeChatCompletionsRequest(fresh, DEFAULT_DIALECT)
  expect(first.tools?.[0]?.function.parameters === parameters).toBe(false)
  expect(first.tools?.[0]?.function.parameters).toEqual({ type: 'object', title: '1' })
  expect(serializeChatCompletionsBody(fresh, DEFAULT_DIALECT)).toContain('"title":"2"')
  expect(schemaReads).toBe(2)
})

it('keeps slot order, verbatim UTF-16 and tool arguments in direct fetch bytes', () => {
  const text = '𐀀\uE000\uE001\uD800\n"\\'
  const args = '{ "b": 1.50,\n "a": "x" }'
  const user = createUserMessage({ content: [{ type: 'text', text }], source: { kind: 'user' } })
  const call = createAssistantMessage({
    content: [{ type: 'tool-call', id: ToolCallId('c'), name: 'lookup', arguments: args }],
    source: { provider: 'test', model: model.id },
  })
  const request = chatRequest({ system: 's', messages: [user, call, user], tools: [TOOL] })
  const object = serializeChatCompletionsRequest(request, DEFAULT_DIALECT)
  expect(serializeChatCompletionsBody(request, DEFAULT_DIALECT)).toBe(JSON.stringify(object))
  expect(object.messages.slice(1)).toEqual([
    { role: 'user', content: text },
    { role: 'assistant', tool_calls: [{ id: 'c', type: 'function', function: { name: 'lookup', arguments: args } }] },
    { role: 'user', content: text },
  ])
})

it('invalidates the projected envelope on nested edits, hooks and replacement dialects', () => {
  const user = createUserMessage({ content: [{ type: 'text', text: 'question' }], source: { kind: 'user' } })
  const field = { type: 'string', title: 'first' }
  const parameters = { type: 'object', properties: { field } }
  const tools = Object.freeze([{ ...TOOL, parameters }])
  const input = chatRequest({ messages: [user], tools, temperature: 0.25 })
  const dialect = { ...DEFAULT_DIALECT, sampling: true }
  const body = () => serializeChatCompletionsBody(input, dialect)
  expect(body()).toContain('"title":"first"')
  field.title = 'second'
  expect(body()).toContain('"title":"second"')
  Object.defineProperty(field, 'title', { enumerable: true, get: () => 'third' })
  expect(body()).toContain('"title":"third"')
  Object.setPrototypeOf(field, { toJSON: () => ({ type: 'string', title: 'fourth' }) })
  expect(body()).toContain('"title":"fourth"')
  expect(body()).toContain('"temperature":0.25')
  dialect.sampling = false
  expect(body()).not.toContain('"temperature"')
  for (const title of ['fifth', 'sixth']) {
    const frozen = Object.freeze([Object.freeze({ ...TOOL, parameters: Object.freeze({ type: 'object', title }) })])
    const fresh = chatRequest({ messages: [user], tools: frozen })
    const result = serializeChatCompletionsBody(fresh, Object.freeze({ ...dialect }))
    expect(result).toContain(JSON.stringify(title))
    expect(serializeChatCompletionsBody(fresh, dialect)).toBe(result)
  }
})

it('projects the same eager object and fetch string on cold and reused frames', () => {
  const message = createUserMessage({ content: [{ type: 'text', text: 'one' }], source: { kind: 'user' } })
  const request = chatRequest({ system: 'top\nline', messages: [message], tools: [TOOL] })
  const dialect = Object.freeze({ ...DEFAULT_DIALECT })
  const first = serializeChatCompletionsRequest(request, dialect)
  const expected = JSON.stringify(first)
  expect(serializeChatCompletionsBody(request, dialect)).toBe(expected)
  expect(Object.getOwnPropertyDescriptor(first, 'messages')?.value).toBe(first.messages)
  expect(Reflect.set(first, 'model', 'changed')).toBe(true)
  expect(serializeChatCompletionsBody(request, dialect)).toBe(expected)
  const next = serializeChatCompletionsRequest(request, dialect)
  expect(JSON.stringify(next)).toBe(expected)
  expect(first.messages).not.toBe(next.messages)
  expect(first.tools).not.toBe(next.tools)
})

it('reads user message accessors in baseline order without serializing the input', () => {
  const log: string[] = []
  const block = {
    get type() { log.push('type'); return 'text' as const },
    get text() { log.push('text'); return 'value' },
    toJSON() { throw new Error('unexpected block serialization') },
  }
  const message = {
    ...createUserMessage({ content: [], source: { kind: 'user' } }),
    get role() { log.push('role'); return 'user' as const },
    get source() { log.push('source'); return { get kind() { log.push('kind'); return 'user' as const } } },
    get content() { log.push('content'); return [block] },
    toJSON() { throw new Error('unexpected message serialization') },
  }
  const request = chatRequest({ messages: [message] })
  const order = ['role', 'role', 'source', 'kind', 'source', 'kind', 'content', 'type',
    'role', 'role', 'role', 'content', 'type', 'type', 'text']
  const object = serializeChatCompletionsRequest(request, DEFAULT_DIALECT)
  expect(log.splice(0)).toEqual(order)
  expect(object.messages).toEqual([{ role: 'user', content: 'value' }])
  expect(serializeChatCompletionsBody(request, DEFAULT_DIALECT)).toBe(JSON.stringify(object))
  expect(log).toEqual(order)
})

it('shallow-copies schema roots while preserving nested references on the object path', () => {
  const nested = { title: 'current' }
  const parameters = { type: 'object', properties: { value: nested } }
  const user = createUserMessage({ content: [{ type: 'text', text: 'hi' }], source: { kind: 'user' } })
  const request = chatRequest({ messages: [user], tools: [{ ...TOOL, parameters }] })
  const result = serializeChatCompletionsRequest(request, DEFAULT_DIALECT)
  const copy = result.tools?.[0]?.function.parameters
  expect(copy).not.toBe(parameters)
  expect(copy?.['properties']).toBe(parameters.properties)
  expect(serializeChatCompletionsBody(request, DEFAULT_DIALECT)).toBe(JSON.stringify(result))
})

it('captures enabled request fields in baseline order without enumerating unrelated options', () => {
  const reads: string[] = []
  const message = createUserMessage({ content: [{ type: 'text', text: 'hello' }], source: { kind: 'user' } })
  const tool = {
    get name() { reads.push('name'); return 'check' },
    get description() { reads.push('description'); return 'Check' },
    get parameters() {
      reads.push('parameters')
      return { type: 'object' as const, get unrelated() { reads.push('parameters.unrelated'); return 'copied' } }
    },
  }
  const base = chatRequest({ messages: [message], tools: [tool], system: 'instructions' })
  const options = new Proxy(Object.defineProperties(base.options, {
    unused: { enumerable: true, get() { throw new Error('unrelated extension') } },
    temperature: { enumerable: true, get() { throw new Error('sampling disabled') } },
  }), {
    get(target, key, receiver) {
      reads.push(String(key))
      return Reflect.get(target, key, receiver)
    },
  })
  const input = {
    model: base.model,
    get unrelated() { throw new Error('unrelated request extension') },
    get options() { reads.push('options'); return options },
    get maxTokens() { reads.push('maxTokens'); return 400 },
  }
  const flags = { ...DEFAULT_DIALECT, sampling: false, stop: true, tools: true, reasoningReplay: 'auto' as const }
  const body = serializeChatCompletionsRequest(input, flags)
  const expected = [
    'options', 'options', 'messages', 'options', 'system', 'options', 'system',
    'model', 'messages', 'messages', 'outputFormat', 'model', 'options', 'maxTokens', 'maxTokens',
    'options', 'stop', 'reasoningEffort', 'options', 'tools', 'tools', 'tools', 'name', 'description',
    'parameters', 'parameters.unrelated', 'toolChoice',
  ]
  expect(reads.splice(0)).toEqual(expected)
  expect(body.tools?.[0]?.function).toEqual({ name: 'check', description: 'Check', parameters: { type: 'object', unrelated: 'copied' } })
  expect(serializeChatCompletionsBody(input, flags)).toBe(JSON.stringify(body))
  expect(reads).toEqual(expected)
})
