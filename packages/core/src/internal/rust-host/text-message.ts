import { rememberDetachedMessage } from '../../message/detached.ts'
import type { Message, UserMessage } from '../../message/message.ts'
import { deepFreeze } from '../../primitives/freeze.ts'

/** Materialize the portable text shape with a fresh host identity. */
export function textMessageView(
  text: string, type: 'text', kind: 'user', role: 'user', randomId: () => string,
): UserMessage {
  const id = randomId() as UserMessage['id']
  // JS callers can supply a nonprimitive. Detach it before freezing, as for a general message.
  const block = Object.freeze({ type, text: typeof text === 'string' ? text : deepFreeze(structuredClone(text)) })
  const content = Object.freeze([block])
  return rememberDetachedMessage(Object.freeze({ role, content, source: Object.freeze({ kind }), id }))
}

export function detachMessage<T extends Message>(message: T): T {
  return rememberDetachedMessage(deepFreeze(structuredClone(message)))
}

export function userMessageView<T extends Omit<UserMessage, 'id' | 'role'>>(
  input: T, role: 'user', randomId: () => string,
) {
  return detachMessage({ ...input, role, id: randomId() as UserMessage["id"] })
}
