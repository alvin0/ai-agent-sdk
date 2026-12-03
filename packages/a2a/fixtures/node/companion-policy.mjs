import assert from 'node:assert/strict'
import { createA2AAgentLink } from '@alvin0/ai-agent-sdk-a2a/client'
import { Role, TaskState } from '@alvin0/ai-agent-sdk-a2a/server'

const send = {
  teamId: 'fixture', sender: 'lead', senderAgentId: 'lead', messageId: 'stream-evidence',
  content: [{ type: 'text', text: 'Return the synthetic result.' }],
}
const working = TaskState.TASK_STATE_WORKING
const failed = TaskState.TASK_STATE_FAILED
const completed = TaskState.TASK_STATE_COMPLETED
const textPart = text => ({ content: { $case: 'text', value: text } })
const message = (text, taskId = 'task') => ({
  messageId: 'agent', role: Role.ROLE_AGENT, taskId, contextId: 'context', parts: [textPart(text)],
})
const frame = ($case, value) => ({ payload: { $case, value } })
const status = (state, text = '') => frame('statusUpdate', {
  taskId: 'task', contextId: 'context', status: { state, message: message(text) },
})
const artifact = text => frame('artifactUpdate', {
  taskId: 'task', contextId: 'context', artifact: { parts: [textPart(text)] },
})

async function stream(frames, options = {}) {
  let offset = 0
  let returned = 0
  const observations = []
  const link = await createA2AAgentLink({
    agentId: 'packed-a2a-reducer', streaming: true, ...options,
    client: {
      sendMessageStream: () => ({ [Symbol.asyncIterator]() { return {
        async next() { return offset < frames.length ? { value: frames[offset++], done: false } : { done: true } },
        async return() { returned++; return { done: true } },
      } } }),
    },
    onStreamEvent(event) {
      observations.push({
        kind: event.payload.$case, frozen: Object.isFrozen(event) && Object.isFrozen(event.payload.value),
      })
      options.onStreamEvent?.(event)
    },
  })
  const outcome = await link.send(send).then(result => ({ result }), error => ({ error }))
  return { ...outcome, observations, returned }
}

async function verifyStreamLimits() {
  const artifactText = 'synthetic 🧪 \ud800'
  const frames = [status(working), artifact(artifactText), status(failed, 'status fallback')]
  const size = frame => new TextEncoder().encode(JSON.stringify(frame)).byteLength
  const exact = await stream(frames, {
    maxStreamEvents: frames.length,
    maxStreamBytes: frames.reduce((bytes, frame) => bytes + size(frame), 0),
    onStreamEvent() { throw new Error('observer failure must be contained') },
  })
  assert.deepEqual(exact.result, {
    kind: 'task', succeeded: false, text: artifactText, contextId: 'context', taskId: 'task',
    state: 'TASK_STATE_FAILED',
  })
  assert.deepEqual(exact.observations.map(event => event.kind), ['statusUpdate', 'artifactUpdate', 'statusUpdate'])
  assert.ok(exact.observations.every(event => event.frozen))
  assert.equal(exact.returned, 0)

  for (const maxStreamEvents of [1, 2]) {
    const limited = await stream(frames, { maxStreamEvents, maxStreamBytes: size(frames[0]) })
    assert.match(limited.error?.message ?? '', maxStreamEvents === 1 ? /1-event limit/ : /byte limit/)
    assert.deepEqual(limited.observations.map(event => event.kind), ['statusUpdate'])
    assert.equal(limited.returned, 1)
  }
}

async function verifyResultPrecedence() {
  const task = frame('task', {
    id: 'task', contextId: 'context', status: { state: completed }, artifacts: [], history: [message('task history')],
  })
  const taskResult = await stream([task, artifact('ignored artifact'), status(undefined)])
  assert.equal(taskResult.result?.text, 'task history')
  assert.equal(taskResult.result?.state, 'TASK_STATE_COMPLETED')
  assert.equal(taskResult.result?.succeeded, true)

  const messageTask = await stream([
    task, artifact('ignored artifact'), frame('message', message('message text')), status(failed),
  ])
  assert.equal(messageTask.result?.kind, 'task')
  assert.equal(messageTask.result?.text, 'message text')
  assert.equal(messageTask.result?.succeeded, false)

  const reads = []
  const standalone = frame('message', message('standalone', ''))
  Object.defineProperty(standalone, 'metadata', { enumerable: true, get() { reads.push('read'); return 'fixture' } })
  const messageResult = await stream([standalone], { onStreamEvent() { reads.push('observer') } })
  assert.deepEqual(reads, ['read', 'read', 'observer'])
  assert.equal(messageResult.result?.kind, 'message')
  assert.equal(messageResult.result?.text, 'standalone')
}

export async function runCompanionFixture() {
  await verifyStreamLimits()
  await verifyResultPrecedence()
  const empty = await stream([])
  assert.match(empty.error?.message ?? '', /without a message or task/)
  assert.equal(empty.returned, 0)
}
