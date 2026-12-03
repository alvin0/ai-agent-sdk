import { expect, it } from 'vitest'
import {
  createAgentRuntime, defineTool, type RuntimeAgentRunEvent, type RuntimeAgentRunHandle,
} from '@alvin0/ai-agent-sdk-core'
import { codexPlugin, memoryCodexCredentialStore } from '@alvin0/ai-agent-sdk-provider-codex'

const model = 'gpt-6-luna'
const partialArguments = '{"amount":12'
const completeArguments = partialArguments + '}'
const firstText = 'I will check.'
const finalText = 'RESULT=12'
const initialCall = { type: 'function_call', id: 'item-interrupted', call_id: 'call-interrupted', name: 'apply_credit' }
const recoveredCall = { ...initialCall, id: 'item-recovered', call_id: 'call-recovered' }

function message(id: string, text: string) {
  return [
    { type: 'response.output_item.added', item: { id, type: 'message' } },
    { type: 'response.output_text.delta', item_id: id, delta: text },
    { type: 'response.output_item.done', item: {
      id, type: 'message', content: [{ type: 'output_text', text }],
    } },
  ]
}

function completed(id: string, inputTokens: number) {
  return { type: 'response.completed', response: { id,
    usage: { input_tokens: inputTokens, output_tokens: 2, total_tokens: inputTokens + 2 },
  } }
}

async function collect(handle: RuntimeAgentRunHandle) {
  const outcome = handle.result.then(result => ({ result }), (failure: unknown) => ({ failure }))
  const events: RuntimeAgentRunEvent[] = []
  for await (const event of handle) events.push(event)
  return { outcome: await outcome, events }
}

it('closes a Codex stream interrupted during tool arguments and recovers only on a new caller run', async () => {
  const responses = [
    [...message('message-interrupted', firstText),
      { type: 'response.output_item.added', item: initialCall },
      { type: 'response.function_call_arguments.delta', item_id: initialCall.id, delta: partialArguments }],
    [{ type: 'response.output_item.added', item: recoveredCall },
      { type: 'response.function_call_arguments.delta', item_id: recoveredCall.id, delta: completeArguments },
      { type: 'response.output_item.done', item: { ...recoveredCall, arguments: completeArguments } },
      completed('response-recovery-tool', 7)],
    [...message('message-recovered', finalText), completed('response-recovery-text', 9)],
  ]
  const token = `e30.${Buffer.from(JSON.stringify({
    exp: Math.floor(Date.now() / 1_000) + 3_600,
  })).toString('base64url')}.fixture`
  const requests: Array<{ path: string; model: string; input: Array<{ type: string; call_id?: string }> }> = []
  const effects: number[] = []
  const tool = defineTool<{ amount: number }>({
    name: initialCall.name, description: 'Apply a synthetic credit.',
    parameters: { type: 'object', properties: { amount: { type: 'integer' } },
      required: ['amount'], additionalProperties: false },
    execute({ amount }) {
      effects.push(amount)
      return { applied: amount }
    },
  })
  const runtime = await createAgentRuntime({ providers: [codexPlugin({
    authStore: memoryCodexCredentialStore({
      tokens: { id_token: token, access_token: token, refresh_token: 'fixture-no-io' },
    }),
    defaultModel: model, models: [{ id: model }],
    retryPolicy: {
      mode: 'normal', maxRetries: 2, retryableCodes: ['STREAM_CLOSED'],
      backoff: { initialDelayMs: 1, maxDelayMs: 1, jitterRatio: 0 },
    },
    requestTimeoutMs: 1_500,
    fetch: async (input, init) => {
      const frames = responses[requests.length]
      const url = new URL(input instanceof Request ? input.url : String(input))
      const body = JSON.parse(String(init?.body))
      requests.push({ path: url.pathname, model: body.model, input: body.input })
      if (frames === undefined) throw new Error('Unexpected additional Codex request')
      return new Response(frames.map(frame => `data: ${JSON.stringify(frame)}\n\n`).join(''), {
        headers: { 'content-type': 'text/event-stream' },
      })
    },
  })] })
  try {
    const session = runtime.agent({
      id: 'codex-eof-fixture', instructions: 'Exercise the synthetic credit tool.', tools: [tool], compaction: false,
    }).createSession()

    const interrupted = await collect(session.stream('Try to apply the synthetic credit.'))
    expect(requests).toHaveLength(1)
    expect(effects).toEqual([])
    expect(session.isRunning).toBe(false)
    expect(interrupted.events.filter(event => event.type === 'assistant-delta'))
      .toMatchObject([{ text: firstText }])
    expect(interrupted.events.filter(event => event.type === 'tool-call' || event.type === 'tool-result')).toEqual([])
    expect(interrupted.outcome).toMatchObject({ failure: { code: 'STREAM_CLOSED', report: {
      status: 'error', usage: { authoritative: false },
      errors: expect.arrayContaining([expect.objectContaining({ code: 'USAGE_MISSING' })]),
      operationCounts: { tool: { total: 0 } },
      modelCalls: [{ status: 'error', attempts: [{
        status: 'error', error: { code: 'STREAM_CLOSED' }, endedAt: expect.any(String),
      }] }],
    } } })
    expect(interrupted.events.at(-1)).toMatchObject({ type: 'error', error: { code: 'STREAM_CLOSED' } })

    const recovered = await collect(session.stream('Explicitly apply the credit once after the interruption.'))
    expect(requests.map(request => [request.path, request.model]))
      .toEqual(Array.from({ length: 3 }, () => ['/backend-api/codex/responses', model]))
    expect(requests[1]?.input.filter(item => item.call_id === initialCall.call_id)).toMatchObject([
      { type: 'function_call', arguments: partialArguments },
      { type: 'function_call_output', output: expect.stringContaining('interrupted before a result was recorded') },
    ])
    expect(requests[2]?.input.filter(item => item.call_id === recoveredCall.call_id)).toMatchObject([
      { type: 'function_call', arguments: completeArguments },
      { type: 'function_call_output', output: expect.stringContaining('"applied": 12') },
    ])
    expect(effects).toEqual([12])
    expect(recovered.events.filter(event => event.type === 'tool-call' || event.type === 'tool-result'))
      .toMatchObject([
        { type: 'tool-call', callId: recoveredCall.call_id, name: recoveredCall.name, input: { amount: 12 } },
        { type: 'tool-result', callId: recoveredCall.call_id, name: recoveredCall.name, status: 'completed' },
      ])
    expect(recovered.outcome).toMatchObject({ result: {
      completed: true, text: finalText, report: {
        status: 'success', errors: [], usage: { authoritative: true, reported: { totalTokens: 20 } },
        operationCounts: { tool: { total: 1, success: 1 } },
        modelCalls: Array.from({ length: 2 }, () => ({
          status: 'success', attempts: [{ status: 'success', endedAt: expect.any(String) }],
        })),
      },
    } })
  } finally {
    await runtime.close()
  }
})
