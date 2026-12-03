import type { Message } from './message.ts'

const detached = new WeakSet<Message>()

export function rememberDetachedMessage<T extends Message>(message: T): T {
  if (typeof message === 'object' && message !== null) detached.add(message)
  return message
}

export function isDetachedMessage(message: Message): boolean {
  return detached.has(message)
}
