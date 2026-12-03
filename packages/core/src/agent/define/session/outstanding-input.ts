import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'
import type { Message } from '../../../message/index.ts'
import { isManagedTeamNotice } from '../../history/input-work.ts'
import { isStoredHistoryMessages } from '../../history/project.ts'

const reverse = Array.prototype.reverse
const iterate = Array.prototype[Symbol.iterator]

export function hasOutstandingInput(messages: readonly Message[]): boolean {
  const native = getRustRuntime()?.hasOutstandingSessionInput
  if (native !== undefined && isStoredHistoryMessages(messages)
    && Array.prototype.reverse === reverse && Array.prototype[Symbol.iterator] === iterate) {
    return native(messages.length, address => inputFact(messages, address))
  }
  return compatibleOutstandingInput(messages)
}

function compatibleOutstandingInput(messages: readonly Message[]): boolean {
  for (const message of [...messages].reverse()) {
    if (message.source.kind === 'app') {
      if (message.source.producer === 'turn-interrupted') return false
      if (message.role === 'user' && !isManagedTeamNotice(message)) continue
    }
    return message.role === 'user'
  }
  return false
}

function inputFact(messages: readonly Message[], address: number): boolean {
  const fact = address % 4
  const message = messages[(address - fact) / 4]!
  switch (fact) {
    case 0: return message.source.kind === 'app'
    case 1: return (message.source as { producer?: unknown }).producer === 'turn-interrupted'
    case 2: return message.role === 'user'
    case 3: return isManagedTeamNotice(message)
    default: return false
  }
}
