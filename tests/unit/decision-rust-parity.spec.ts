import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { ModelAdapter } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions, ModelInvocationContext, StreamChunk } from '@alvin0/ai-agent-sdk-core/provider'
import { llmDecisionAdapter, type DecisionRequest } from '@alvin0/ai-agent-sdk-decision-adapter'
import { typesafeAdapter } from '@alvin0/ai-agent-sdk-provider-typesafe'
import { openAiDecisionAdapter } from '@alvin0/ai-agent-sdk-provider-openai/decisions'

const fixture = new URL('../fixtures/parity/decision/evaluate.json', import.meta.url)
const recorded = JSON.parse(readFileSync(fixture, 'utf8')) as readonly {
  input: DecisionRequest
  raw: unknown
  chunks: StreamChunk[]
}[]

async function replay() {
  return Promise.all(recorded.map(async ({ input, raw, chunks }) => {
    const { provider } = input
    const accounting: unknown[] = []
    let wire: unknown
    const context = { startProviderAttempt: async () => ({
      traceparent: '00-0123456789abcdef0123456789abcdef-0123456789abcdef-01',
      end: (value: unknown) => accounting.push(value),
    }) } as unknown as ModelInvocationContext
    const fetch: typeof globalThis.fetch = async (url, init) => {
      wire = { url: String(url), body: init?.body }
      return Response.json(raw, { headers: { 'x-request-id': 'parity-request' } })
    }
    class Fake extends ModelAdapter {
      override async *stream({ signal: _signal, ...options }: GenerateOptions) {
        wire = { ...options, messages: options.messages.map(({ id: _id, ...message }) => message) }
        yield* chunks
      }
    }
    const adapter = provider === 'llm' ? llmDecisionAdapter({ adapter: new Fake() }) : provider === 'openai'
      ? openAiDecisionAdapter({ apiKey: 'test', fetch }) : typesafeAdapter({ apiKey: 'test', fetch })
    try {
      const result = await adapter.evaluate(input, context)
      return { input, raw, chunks, wire, accounting, result }
    } catch (caught) {
      const { code, message } = caught as { code: string; message: string }
      return { input, raw, chunks, wire, accounting, error: { code, message } }
    }
  }))
}

it('replays decision requests, results and accounting recorded from TypeScript', async () => {
  expect(await replay()).toEqual(recorded)
})

it('preserves isolated UTF-16 code units and literal private-use characters in prompts and answers', async () => {
  const key = '\ud800\ue000\ue001'
  const state = { [key]: key }
  const questions = { [key]: { type: 'choice', instructions: key, options: { [key]: null, other: null } } } as const
  const captured: string[] = []
  class Fake extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
      const content = options.messages[0]?.content[0]
      if (content?.type === 'text') captured.push(content.text)
      yield { type: 'block-end', index: 0,
        block: { type: 'text', text: JSON.stringify({ answers: { [key]: { choice: key } } }) } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const llm = llmDecisionAdapter({ adapter: new Fake() })
  const result = await llm.evaluate({ provider: 'llm', model: 'fixture', state, questions })
  expect(captured).toEqual([JSON.stringify({ questions, state })])
  expect(result.answers[key]).toEqual({ type: 'choice', choice: key })

  const native = openAiDecisionAdapter({ apiKey: 'test', async fetch(_, init) {
    captured.push(init?.body as string)
    return Response.json({ model: 'gpt-6-luna', answers: [{ type: 'choice', name: key, choice: key,
      probabilities: [{ value: key, probability: 1 }, { value: 'other', probability: 0 }], confidence: 1 }] })
  } })
  const decoded = await native.evaluate({ provider: 'openai', model: 'gpt-6-luna', state, questions })
  expect(captured[1]).toBe(JSON.stringify({ model: 'gpt-6-luna', input: JSON.stringify(state),
    questions: [{ type: 'choice', name: key, instructions: key, choices: [{ value: key }, { value: 'other' }] }] }))
  expect(decoded.answers[key]).toMatchObject({ type: 'choice', choice: key, probabilities: { [key]: 1 } })
})
