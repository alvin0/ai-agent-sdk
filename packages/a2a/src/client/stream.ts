import {
  TaskState,
  type Message,
  type SendMessageRequest,
  type Task,
} from '@a2a-js/sdk'
import {
  type Client,
  type RequestOptions,
} from '@a2a-js/sdk/client'
import type {
  LinkedAgentResult,
} from '@alvin0/ai-agent-sdk-core/agent'
import { detachedFrozen } from '@alvin0/ai-agent-sdk-core'
import { waitForSettlement } from '@alvin0/ai-agent-sdk-core'
import { byteLength, raceWithSignal } from './values.ts'
import { normalizeMessage, normalizeTask, textOfMessage, textOfParts, taskStateName } from './content.ts'
import type { StreamResponse } from '@a2a-js/sdk'
import { type A2AStream } from '../internal/rust-runtime/index.ts'
import {
  createStreamPolicy, ResultFlag, ResultKind, StreamAdmission, StreamEvent, StreamStatus, TaskId,
} from './stream-policy.ts'

interface StreamLimits {
  maxStreamEvents: number; maxStreamBytes: number; teardownTimeoutMs: number
  onStreamEvent: ((event: StreamResponse) => void) | undefined
}

export async function sendStreaming(
  client: Client, request: SendMessageRequest, options: RequestOptions, limits: StreamLimits,
): Promise<LinkedAgentResult> {
  const policy = createStreamPolicy(limits.maxStreamEvents, limits.maxStreamBytes)
  try {
    return await consumeStream(client, request, options, { limits, policy })
  } finally {
    policy.free?.()
  }
}

async function consumeStream(
  client: Client, request: SendMessageRequest, options: RequestOptions,
  { limits, policy }: { limits: StreamLimits; policy: A2AStream },
): Promise<LinkedAgentResult> {
  const state: StreamState = {
    lastTask: undefined, lastMessage: undefined, taskId: '', contextId: request.message?.contextId ?? '',
    state: undefined, streamedArtifactText: [], streamedStatusText: [],
  }
  const iterator = client.sendMessageStream(request, options)[Symbol.asyncIterator]()
  let exhausted = false
  try {
    while (true) {
      const next = await raceWithSignal(iterator.next(), options.signal)
      if (next.done === true) {
        exhausted = true
        break
      }
      const rawEvent = next.value
      checkStreamBudget(policy.event(byteLength(rawEvent)), limits)
      // A diagnostic observer must never be able to mutate the protocol value
      // before transport state is reduced from it.
      const event = detachedFrozen(rawEvent)
      try { limits.onStreamEvent?.(event) } catch { /* observers do not own transport correctness */ }
      reduceEvent(event, state, policy)
    }
  } finally {
    if (!exhausted) await closeStream(iterator, limits.teardownTimeoutMs)
  }
  return streamResult(state, policy)
}

function checkStreamBudget(admission: number, limits: StreamLimits): void {
  if (admission === StreamAdmission.EventLimit) {
    throw new Error(`A2A stream exceeds the ${limits.maxStreamEvents}-event limit`)
  }
  if (admission === StreamAdmission.ByteLimit) {
    throw new Error(`A2A stream exceeds the ${limits.maxStreamBytes}-byte limit`)
  }
}

function reduceEvent(event: StreamResponse, state: StreamState, policy: A2AStream): void {
  const payload = event.payload
  if (payload === undefined) return
  if (payload.$case === 'task') {
    state.lastTask = payload.value
    state.taskId = payload.value.id
    state.contextId = payload.value.contextId
    state.state = payload.value.status?.state
    policy.observe(StreamEvent.Task, streamStatus(state.state), false)
  } else if (payload.$case === 'message') {
    state.lastMessage = payload.value
    state.contextId = payload.value.contextId
    state.taskId = payload.value.taskId
    policy.observe(StreamEvent.Message, StreamStatus.Undefined, false)
  } else {
    reduceUpdate(payload, state, policy)
  }
}

function streamStatus(state: TaskState | undefined): StreamStatus {
  if (state === undefined) return StreamStatus.Undefined
  if (state === null) return StreamStatus.Null
  return state === TaskState.TASK_STATE_COMPLETED ? StreamStatus.Completed : StreamStatus.Other
}

async function closeStream(iterator: AsyncIterator<StreamResponse>, timeoutMs: number): Promise<void> {
  const close = iterator.return?.bind(iterator)
  if (close !== undefined) {
    const settled = await waitForSettlement(
      Promise.resolve().then(async () => { await close() }),
      timeoutMs,
    )
    if (!settled) {
      throw new Error(`A2A stream teardown exceeded ${timeoutMs}ms`)
    }
  }
}

function streamResult(input: StreamState, policy: A2AStream): LinkedAgentResult {
  const { lastTask, lastMessage, taskId, contextId, state } = input
  const projection = streamProjection(policy, taskId)
  const kind = projection & ResultFlag.Kind
  if (kind === ResultKind.Message && lastMessage !== undefined) return normalizeMessage(lastMessage)
  if (kind === ResultKind.Task && lastTask !== undefined) return taskResult(input, lastTask, projection)
  if (kind === ResultKind.Missing) throw new Error('A2A stream ended without a message or task')
  const messageText = kind === ResultKind.MessageTask ? textOfMessage(lastMessage) : ''
  return Object.freeze({
    kind: 'task',
    succeeded: (projection & ResultFlag.Succeeded) !== 0,
    text: messageText || streamedText(input, projection),
    contextId,
    taskId,
    ...(state === undefined ? {} : { state: taskStateName(state) }),
  })
}

function streamProjection(policy: A2AStream, taskId: string): number {
  const projection = policy.result(TaskId.Unknown)
  return (projection & ResultFlag.Kind) === ResultKind.NeedsTaskId
    ? policy.result(taskId.length === 0 ? TaskId.Empty : TaskId.Present)
    : projection
}

interface StreamState {
  lastTask: Task | undefined; lastMessage: Message | undefined; taskId: string; contextId: string
  state: TaskState | undefined; streamedArtifactText: string[]; streamedStatusText: string[]
}

function reduceUpdate(
  payload: NonNullable<StreamResponse['payload']>, state: StreamState, policy: A2AStream,
): void {
  if (payload.$case === 'statusUpdate') {
    state.taskId = payload.value.taskId
    state.contextId = payload.value.contextId
    state.state = payload.value.status?.state
    const text = textOfMessage(payload.value.status?.message)
    const hasText = text.length > 0
    if (hasText) state.streamedStatusText.push(text)
    policy.observe(StreamEvent.Status, streamStatus(state.state), hasText)
  } else if (payload.$case === 'artifactUpdate') {
    state.taskId = payload.value.taskId
    state.contextId = payload.value.contextId
    const text = textOfParts(payload.value.artifact?.parts ?? [])
    const hasText = text.length > 0
    if (hasText) state.streamedArtifactText.push(text)
    policy.observe(StreamEvent.Artifact, StreamStatus.Undefined, hasText)
  }
}

function streamedText(input: StreamState, projection: number): string {
  if ((projection & ResultFlag.ArtifactText) !== 0) return input.streamedArtifactText.join('')
  if ((projection & ResultFlag.StatusText) !== 0) return input.streamedStatusText.at(-1) ?? ''
  return ''
}

function taskResult(input: StreamState, lastTask: Task, projection: number): LinkedAgentResult {
  const normalized = normalizeTask(lastTask)
  const streamed = streamedText(input, projection)
  const effectiveState = input.state ?? lastTask.status?.state
  return Object.freeze({
    ...normalized,
    succeeded: (projection & ResultFlag.Succeeded) !== 0,
    text: normalized.text || streamed,
    ...(effectiveState === undefined ? {} : { state: taskStateName(effectiveState) }),
  })
}
