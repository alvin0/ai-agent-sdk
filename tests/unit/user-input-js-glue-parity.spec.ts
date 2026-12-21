import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { createUserInputBroker, userInputResponseProblem } from '../../packages/core/src/agent/mode/user-input.ts'
import type { UserInputQuestion } from '../../packages/core/src/agent/mode/user-input.ts'
import { ToolCallId } from '../../packages/core/src/primitives/index.ts'

const fixture = new URL('../fixtures/parity/agent-loop/user-input-glue.json', import.meta.url)
const questions: readonly UserInputQuestion[] = [{
  id: 'choice', header: 'Choice', question: 'Which option?', allowFreeForm: true,
  options: [{ label: 'First', description: 'Select the first option.' }, { label: 'Second', description: 'Select the second.' }],
}]

it('replays response validation, synchronous answers, and cancelled user waits', async () => {
  const broker = createUserInputBroker({ maxPending: 1 })
  const valid = { answers: { choice: { answers: ['First'] } } }
  const invalid = { answers: { choice: { answers: [' '] } } }
  const extra = { answers: { ...valid.answers, extra: { answers: ['Other'] } } }
  const order: unknown[] = []
  broker.onRequest(request => {
    order.push(broker.pending().map(item => item.requestId))
    if (request.requestId === 'auto') {
      order.push(broker.resolve(request.requestId, invalid))
      order.push(broker.resolve(request.requestId, valid))
    }
  })
  const ask = (id: string, signal?: AbortSignal) => broker.request({
    requestId: ToolCallId(id), callId: ToolCallId(id), turn: 1, step: 1, questions, isBlocking: true,
  }, signal)
  const response = await ask('auto')
  const controller = new AbortController()
  const pending = ask('wait', controller.signal)
  const overflow = await ask('overflow').catch((error: Error) => error.message)
  const duplicate = await ask('wait').catch((error: Error) => error.message)
  controller.abort()
  const actual = {
    order, response, overflow, duplicate, aborted: await pending,
    problems: [undefined, invalid, extra, valid].map(value => userInputResponseProblem(questions, value) ?? null),
    responseFrozen: Object.isFrozen(response), pending: broker.pending(),
  }
  expect(actual).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
