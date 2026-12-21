import type { Message, TextBlock } from '@alvin0/ai-agent-sdk-core'

// Match the host reads in appendMessage / appendContent before JSON serialization.
// The preceding phase controls whether the comparison getter is observable.
// Message grouping, wire spelling and dialect selection remain in the codec.
export function captureMessages(messages: readonly Message[]): unknown {
  return messages.map(message => {
    if (message.role === 'system') return message
    const role = message.role
    let previous: TextBlock['phase']
    const content = message.content.map(block => {
      if (block.type !== 'text') {
        if (block.type !== 'image' && block.type !== 'document') previous = undefined
        return block
      }
      const { phase, next } = readPhase(block, previous)
      previous = next
      const type = block.type
      const annotations = role === 'assistant' ? block.annotations : undefined
      return { type, phase, annotations, text: block.text }
    })
    return { role, content }
  })
}

function readPhase(block: TextBlock, previous: TextBlock['phase']) {
  if (block.type === 'text' && block.phase !== undefined && previous !== undefined && previous !== block.phase) {
    previous = undefined
  }
  if (block.type === 'text' && block.phase !== undefined) {
    const phase = block.phase
    return { phase, next: phase }
  }
  return { phase: undefined, next: previous }
}
