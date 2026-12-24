import { captureImage } from './media.ts'
import { Role } from '@a2a-js/sdk'
import { detachedFrozen, waitForSettlement } from '@alvin0/ai-agent-sdk-core'

/**
 * The link already owns the operation, deadline and stream reducer. Do not
 * start another Core task for an individual client call or iterator pull.
 * Keep the client result and its rejection reason in the host.
 */
export async function runA2AEffect<T>(_name: string, invoke: () => T | Promise<T>, signal?: AbortSignal): Promise<T> {
  signal?.throwIfAborted()
  return receive(Promise.resolve(invoke()), signal, false)
}

export function sendUnary(client: StreamArgs[0], request: Request, options: StreamArgs[2], signal: AbortSignal) {
  return runA2AEffect('sendMessage', () => client.sendMessage(request, options), signal)
}

// A peer yields one complete event at a time. Suspend once for the whole
// reader. Await the next pull only after Rust has admitted and reduced the
// current event, including its diagnostic delivery.
type StreamArgs = Parameters<typeof import('./stream.ts').sendStreaming>
type StreamEvent = import('@a2a-js/sdk').StreamResponse

export async function drainStream([client, request, options, limits]: StreamArgs,
  accept: (deliver: (value: StreamEvent) => string, limits: StreamArgs[3], encoded: string, event: StreamEvent) => void,
  finish: (timeout?: number, task?: () => string) => string): Promise<LinkResult> {
  // A task replaces its predecessor. Keep the detached diagnostic value
  // as a host handle. Rust asks for the full value only for a task result.
  let task: Task | undefined
  function deliver(value: StreamEvent): string {
    const event = detachedFrozen(value)
    const observer = limits.onStreamEvent
    if (observer != null) {
      try { Reflect.apply(observer, limits, [event]) } catch { /* Diagnostic callbacks are isolated. */ }
    }
    const payload = event.payload
    if (payload?.$case !== 'task') return JSON.stringify(event)
    task = payload.value
    const state = task.status?.state
    return JSON.stringify([task.id, task.contextId, state, state !== undefined])
  }
  const iterator = client.sendMessageStream(request, options)[Symbol.asyncIterator]()
  try {
    const next = iterator.next.bind(iterator)
    const signal = options.signal
    async function pump() {
      for (;;) {
        signal?.throwIfAborted()
        const item = await next()
        signal?.throwIfAborted()
        if (item.done === true) return
        const event = item.value
        accept(deliver, limits, JSON.stringify(event), event)
      }
    }
    await receive(pump(), signal)
  } catch (error) {
    const close = iterator.return?.bind(iterator)
    if (close) {
      const pending = runA2AEffect('closeStream', () => close())
      const timeout = limits.teardownTimeoutMs
      if (!await waitForSettlement(pending, timeout)) finish(timeout)
    }
    throw error
  }
  return Object.freeze(JSON.parse(finish(undefined, () => JSON.stringify(task))) as LinkResult)
}

// Capture only the fields consumed by the client. Serializing the original
// block would invoke unrelated accessors and user-provided toJSON methods.
export function captureLinkInput(input: import('@alvin0/ai-agent-sdk-core/agent').LinkedAgentSendInput,
  options: import('./types.ts').A2AAgentLinkOptions) {
  const messageId = input.messageId
  const content = input.content.map(block => {
    if (block.type === 'text') return { type: 'text', text: block.text }
    if (block.type !== 'image') return structuredClone(block)
    return captureImage(block)
  })
  const message = { messageId, content, teamId: input.teamId, sender: input.sender, senderAgentId: input.senderAgentId }
  return [message, {
    acceptedOutputModes: options.acceptedOutputModes,
    historyLength: options.historyLength === undefined ? undefined : options.historyLength,
    requestMetadata: { teamId: input.teamId, sender: input.sender },
  }] as const
}

type LinkInput = import('@alvin0/ai-agent-sdk-core/agent').LinkedAgentSendInput
type LinkResult = import('@alvin0/ai-agent-sdk-core/agent').LinkedAgentResult
type Message = import('@a2a-js/sdk').Message
type Task = import('@a2a-js/sdk').Task
type Request = import('@a2a-js/sdk').SendMessageRequest
type Options = import('./types.ts').A2AAgentLinkOptions

interface UnaryPlan {
  stream?: {
    send(drain: typeof drainStream, inputs: StreamArgs): Promise<LinkResult>
    complete(key: string, encoded: string, context: string): void
    maxStreamEvents: number
    maxStreamBytes: number
    teardownTimeoutMs: number
  }
  timeout: number
  reserve(key: string, now: number): string
  frame(packet: string): string
  finish(key: string, encoded: string, response: Message | Task, read: typeof readReply): string
  release(key: string): void
}

function readReply(value: Message | Task): string {
  if (!('messageId' in value)) {
    // Only read a history message's parts if the baseline would fall back
    // to it. In particular, never serialize the peer's task a second time.
    const readParts = (parts: Message['parts']) => parts.flatMap(part =>
      part.content?.$case === 'text' ? [{ content: { $case: 'text', value: part.content.value } }] : [])
    const state = value.status?.state
    const artifacts = value.artifacts.map(artifact => ({ parts: readParts(artifact.parts) }))
    const message = value.status?.message
    const parts = message === undefined ? [] : readParts(message.parts)
    const last = [...value.history].reverse().find(entry => entry.role === Role.ROLE_AGENT)
    const hasText = (part: (typeof parts)[number]) => part.content.value.length > 0
    const history = last && !artifacts.some(entry => entry.parts.some(hasText)) && !parts.some(hasText)
      ? [{ role: Role.ROLE_AGENT, parts: readParts(last.parts) }] : []
    return JSON.stringify({ status: { state, message: { parts } }, artifacts, history, contextId: value.contextId,
      id: value.id })
  }
  const role = value.role
  const parts = value.parts.map(part => part.content?.$case === 'text' ? part.content.value : null)
  return JSON.stringify([role, parts, value.contextId, value.taskId.length === 0 ? '' : value.taskId])
}

// A single host promise owns the timer and cancellation listener. The child
// signal cannot have propagation stopped by a listener on the public signal.
function receive<T>(pending: Promise<T>, signal?: AbortSignal, fallback = true) {
  if (!signal) return pending
  const child = AbortSignal.any([signal])
  return new Promise<T>((resolve, reject) => {
    const abort = () => reject(fallback ? signal.reason ?? new Error('A2A operation aborted') : child.reason)
    if (child.aborted) abort()
    else child.addEventListener('abort', abort, { once: true })
    void Promise.resolve(pending).then(
      reply => { child.removeEventListener('abort', abort); resolve(reply) },
      error => { child.removeEventListener('abort', abort); reject(error) },
    )
  })
}

/** Undefined SDK properties are absent in the JSON frame. */
function restoreAbsentFields({ message, configuration }: Request, senderAgentId: unknown): void {
  if (message) {
    for (const part of message.parts) part.metadata = undefined
    if (message.metadata) message.metadata['senderAgentId'] = senderAgentId
  }
  if (configuration) configuration.taskPushNotificationConfig = undefined
}

export function prepareUnary(link: { client: import('@a2a-js/sdk/client').Client }, options: Options,
  plan: UnaryPlan, logged: (input: LinkInput) => Promise<LinkResult>) {
  async function send(input: LinkInput) {
    const key = JSON.stringify([input.teamId, input.sender])
    let timer: ReturnType<typeof setTimeout> | undefined
    let expire: ((reason: unknown) => void) | undefined
    try {
      const context = plan.reserve(key, Date.now())
      const [message, settings] = captureLinkInput(input, options)
      const request = JSON.parse(plan.frame(JSON.stringify([message, JSON.parse(context), settings]))) as Request
      restoreAbsentFields(request, message.senderAgentId)
      const controller = new AbortController()
      const parent = input.signal
      const signal = parent === undefined ? controller.signal : AbortSignal.any([parent, controller.signal])
      timer = setTimeout(() => {
        controller.abort(new DOMException('The operation was aborted due to timeout', 'TimeoutError'))
        expire?.(controller.signal.reason)
      }, plan.timeout)
      timer.unref?.()
      const requestOptions = options.serviceParameters === undefined ? { signal }
        : { signal, serviceParameters: options.serviceParameters }
      signal.throwIfAborted()
      if (plan.stream) {
        const { maxStreamEvents, maxStreamBytes, teardownTimeoutMs } = plan.stream
        const result = await plan.stream.send(drainStream, [link.client, request, requestOptions, {
          maxStreamEvents, maxStreamBytes, teardownTimeoutMs, onStreamEvent: options.onStreamEvent,
        }])
        plan.stream.complete(key, JSON.stringify(result), JSON.stringify(result.contextId))
        return result
      }
      // The timer can settle the host wait even when a peer suppresses abort propagation.
      const pending = link.client.sendMessage(request, requestOptions)
      const reply = await (parent === undefined ? new Promise<Message | Task>((resolve, reject) => {
        expire = reject
        void Promise.resolve(pending).then(resolve, reject)
      }) : receive(pending, signal))
      return Object.freeze(JSON.parse(plan.finish(key, JSON.stringify(reply), reply, readReply)) as LinkResult)
    } catch (error) {
      plan.release(key)
      throw error
    } finally {
      if (timer !== undefined) clearTimeout(timer)
    }
  }
  return (input: LinkInput) => {
    if ('logger' in input || 'signal' in input || plan.timeout > 0xffff_ffff) return logged(input)
    return send(input)
  }
}

// Separately advertised so older carriers retain their stream driver.
export const prepareStream = prepareUnary
