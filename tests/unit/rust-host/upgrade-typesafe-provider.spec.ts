import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { booleanQuestion, choiceQuestion, scoreQuestion } from '@alvin0/ai-agent-sdk-decision-adapter'
import { typesafeAdapter } from '@alvin0/ai-agent-sdk-provider-typesafe'
import type { EndProviderAttemptInput, ModelInvocationContext } from '@alvin0/ai-agent-sdk-core/provider'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'typesafe.json')
const traceparent = '00-0123456789abcdef0123456789abcdef-0123456789abcdef-01'
const model = 'jev-latest'
const state = { message: 'Refund urgently please' }
const questions = {
  route: choiceQuestion('Choose department', { billing: 'Refunds', support: 'Bugs' }),
  urgency: scoreQuestion('Urgency?', ['low', 'high']),
  urgent: booleanQuestion('Is urgent?', { true: 'time sensitive', false: 'routine' }),
}
const result = {
  model: 'jev-1.13.0',
  answers: {
    route: { type: 'choice', choice: 'billing', probabilities: { billing: 0.9, support: 0.1 }, confidence: 0.8 },
    urgency: { type: 'score', score: 0.9, legend: { '0': 'low', '1': 'high' },
      probabilities: { '0': 0.1, '1': 0.9 }, confidence: 0.8 },
    urgent: { type: 'noul', noul: 0.95 },
  },
  usage: { input_tokens: 123, output_tokens: 17 },
}
function failure(error: { code: string, message: string, status?: number, failure?: unknown }) {
  return { code: error.code, message: error.message,
    ...error.status && { status: error.status }, failure: error.failure }
}
async function scenario(status: number, body: unknown) {
  const log: unknown[] = []
  const context = {
    async startProviderAttempt(input: object) {
      log.push({ start: input })
      return { attemptId: 'offline-attempt', attemptNumber: 1, traceparent,
        end(value: EndProviderAttemptInput) { log.push({ end: value }); return {} } }
    },
  } as unknown as ModelInvocationContext
  const provider = typesafeAdapter({
    apiKey: 'offline', headers: { 'x-fixture': 'offline' },
    async fetch(input, init) {
      const headers = Object.fromEntries(new Headers(init?.headers))
      log.push({ method: init?.method, url: String(input), headers, body: JSON.parse(String(init?.body)) })
      const extra = new Headers({ 'x-request-id': 'req-test' })
      if (status === 429) extra.set('retry-after', '1.25')
      return Response.json(body, { status, headers: extra })
    },
  })
  const answer = await provider.evaluate({ provider: 'typesafe', model, state, questions }, context).catch(failure)
  return { status, body, log, answer }
}

it('captures typed questions, account headers, evidence, failure details and attempt accounting', async () => {
  const cases = [
    await scenario(200, result), await scenario(200, { ...result, answers: {} }),
    await scenario(401, {}), await scenario(429, {}),
  ]
  const data = { state, model, traceparent, cases }
  expect(data).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
