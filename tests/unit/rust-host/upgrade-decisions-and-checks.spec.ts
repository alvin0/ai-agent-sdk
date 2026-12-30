import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import {
  gateBoolean, gateChoice, scoreQuestion, validateDecisionResult,
} from '@alvin0/ai-agent-sdk-decision-adapter'
import {
  ModelAdapter, type GenerateOptions, type ModelInvocationContext, type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import {
  ProviderConformanceError, runProviderConformanceSuite, type ProviderConformanceCaseInput,
} from '@alvin0/ai-agent-sdk-testkit'

const folder = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(folder, 'decisions_and_checks.json')

function capture(call: () => unknown) {
  try { return call() }
  catch (error) {
    if (!(error instanceof Error)) throw error
    return { code: Reflect.get(error, 'code'), message: error.message }
  }
}

function gates() {
  const c = {
    type: 'choice', choice: 'ok', probabilities: { ok: 0.8, review: 0.2 },
    confidence: 0.85, probabilitySource: 'provider',
  } as const
  const policy = { minMargin: 0.5, minProbability: 0.79, minConfidence: 0.85 }
  const b = { type: 'boolean', value: true, probabilityTrue: 0.95, probabilitySource: 'provider' } as const
  const yes = { trueMin: 0.95, falseMax: 0.1 }
  return [
    gateChoice(c, policy), gateChoice(c, { minMargin: 0.7 }),
    gateChoice({ ...c, probabilitySource: 'model-generated' }, policy),
    gateChoice({ ...c, probabilitySource: 'token-logprobs' }, { ...policy, allowedSources: ['token-logprobs'] }),
    gateChoice({ type: 'choice', choice: 'ok' }, policy),
    gateBoolean(b, yes), gateBoolean({ ...b, probabilityTrue: 0.5 }, yes),
    gateBoolean({ ...b, probabilityTrue: 0.1 }, yes),
    capture(() => gateBoolean(b, { falseMax: 0.65, trueMin: 0.3 })),
  ]
}

function scores() {
  const q = { rating: scoreQuestion('Strength?', ['low', 'high']) }
  return [0.8, 0.2, 1.1].map(score => capture(() => validateDecisionResult({
    model: 'fixture', answers: { rating: {
      type: 'score', score, probabilities: { '0': 0.2, '1': 0.8 }, probabilitySource: 'provider',
    } },
  }, q)))
}

const tested = new Set(['success-stream-order', 'complete-usage', 'missing-usage-honesty'])
class Echo extends ModelAdapter {
  calls = 0
  constructor(readonly missing: boolean) { super() }
  override listModels(provider: string) { return Promise.resolve([{ provider, id: 'echo', name: 'Echo' }]) }
  override async *stream(input: GenerateOptions, context?: ModelInvocationContext): AsyncGenerator<StreamChunk> {
    this.calls++
    context?.declareProviderAttemptAccounting?.()
    const opened = await context?.startProviderAttempt?.({
      provider: input.provider, model: input.model, method: 'POST', origin: 'https://fixture.invalid',
    }, input.signal)
    const usage = { inputTokens: 3, outputTokens: 2, totalTokens: 5 }
    opened?.end({ status: 'success', dispatchState: 'sent', ...this.missing ? {} : { reported: usage } })
    yield { type: 'text-delta', index: 0, text: 'hi' }
    yield { type: 'block-end', index: 0, block: { type: 'text', text: 'hi' } }
    if (!this.missing) yield { type: 'usage', usage }
    yield { type: 'finish', reason: { kind: 'stop' } }
  }
}

function make({ id, route, scenario }: ProviderConformanceCaseInput) {
  const model = new Echo(scenario === 'missing-usage')
  let setupCalls = 0
  let cleanupCalls = 0
  const plugin = defineModelProviderPlugin({
    id, routes: [route], displayName: 'fixture',
    setup(registrar) {
      setupCalls++
      const release = registrar.registerAdapter(model)
      return () => { release(); cleanupCalls++ }
    },
  })
  return {
    plugin, route, model: 'echo', expectedAttempts: 1, expectedTotalTokens: 5,
    control: {
      snapshot: () => ({ setupCalls, cleanupCalls, dispatchCalls: model.calls }),
      waitForDispatch: async () => undefined,
    },
  }
}

async function checks(broken: boolean) {
  const inputs: ProviderConformanceCaseInput[] = []
  try {
    await runProviderConformanceSuite({ create(value) {
      if (value.id !== 'case-success' && value.id !== 'case-missing-usage') throw new Error(value.privateSentinel)
      inputs.push(value)
      if (broken) throw new Error(value.privateSentinel)
      return make(value)
    } })
    throw new Error('other cases were not installed')
  } catch (e) {
    if (!(e instanceof ProviderConformanceError)) throw e
    return { inputs, checks: e.report.checks.filter(check => tested.has(check.id)) }
  }
}

it('checks evidence sources, margins, score validation and the conformance lifecycle', async () => {
  const report = { gates: gates(), scores: scores(), valid: await checks(false), failures: await checks(true) }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
