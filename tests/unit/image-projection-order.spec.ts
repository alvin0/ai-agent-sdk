import { describe, expect, it, vi } from 'vitest'
import { historyImages } from '../../packages/core/src/internal/rust-host/history-images.ts'
import { countImages, resolveImageRetention, retainLatestImagesInMessages } from '../../packages/core/src/agent/history/image-retention.ts'
import { createTextMessage } from '../../packages/core/src/message/message.ts'

function image(data: string) {
  return { type: 'image' as const, source: { kind: 'base64' as const, data, mediaType: 'image/png' as const } }
}

describe('image retention host traversal', () => {
  it('preserves the capture, replacement and spread reads of 65bdc1d', () => {
    const reads: string[] = []
    const first = image('a')
    const blocks = [first, image('b')]
    const message = { ...createTextMessage(''), get content() { reads.push('content'); return blocks } }
    const policy = resolveImageRetention({ keepLatest: 0, placeholder() {
      reads.push('render')
      blocks[1] = first
      return 'omitted'
    } })!
    const result = retainLatestImagesInMessages([message], policy)
    expect(reads).toEqual(['content', 'content', 'render', 'content', 'content'])
    expect(result.messages[0]?.content[0]).toBe(result.messages[0]?.content[1])
    expect(result.metrics.imagesPruned).toBe(2)
    expect(Object.isFrozen(result.messages[0]?.content)).toBe(true)
    expect(Object.isFrozen(result.messages[0])).toBe(true)
    expect(Object.isFrozen(result.metrics)).toBe(true)
  })

  it('revisits mutable arrays and shares only identity-based placeholders', () => {
    const block = image('x')
    const message = { ...createTextMessage(''), content: [block] }
    const messages = [message]
    const placeholder = vi.fn(() => '\u{1f600}'.repeat(300))
    const policy = resolveImageRetention({ keepLatest: 0, placeholder })!
    const project = () => retainLatestImagesInMessages(messages, policy)
    const first = project()
    expect(first.messages[0]?.content[0]).toEqual({ type: 'text', text: '\u{1f600}'.repeat(256) })
    expect(first.metrics.bytesSaved).toBe(0)
    expect(first.serializedBytesDelta).toBeLessThan(0)
    message.content.length = 0
    expect(project().messages).toBe(messages)
    message.content.push(block, image('x'))
    const last = project()
    expect(last.messages[0]?.content[0]).toBe(first.messages[0]?.content[0])
    expect(last.messages[0]?.content[1]).not.toBe(first.messages[0]?.content[0])
    expect(placeholder).toHaveBeenCalledTimes(2)
  })

  it('reads receipt context twice but does not descend through arbitrary extensions', () => {
    const trace: string[] = []
    const block = image('a')
    const result = { get additionalContext() { trace.push('context'); return [block] } }
    const event = { get message() { trace.push('message'); return { content: [block] } }, result }
    expect(countImages([event, { type: 'custom', content: [block] }])).toBe(2)
    expect(trace).toEqual(['message', 'message', 'context', 'context'])
  })
})

it('measures canonical image fields in order and falls back to JSON for extensions', () => {
  const reads: string[] = []
  const block = {
    type: 'image' as const,
    get source() {
      reads.push('source')
      return { get kind() { reads.push('kind'); return 'base64' as const },
        get mediaType() { reads.push('mediaType'); return 'image/png' as const },
        get data() { reads.push('data'); return 'abc==' } }
    },
  }
  const widths: number[] = []
  const policy = resolveImageRetention({ keepLatest: 0, placeholder(info) { widths.push(info.serializedBytes); return 'x' } })!
  const extra = { ...image('é"'), field: 'other' }
  retainLatestImagesInMessages([{ ...createTextMessage(''), content: [block, extra] }], policy)
  expect(reads).toEqual(['source', 'kind', 'kind', 'data', 'source', 'kind', 'kind', 'mediaType', 'data',
    'source', 'kind', 'source', 'kind', 'source', 'mediaType'])
  expect(widths).toEqual([image('abc=='), extra].map(value => new TextEncoder().encode(JSON.stringify(value)).byteLength))
})

// Recorded with 65bdc1d retainLatestImagesInEvent. The receipt repeats
// the message payload but additionalContext is a separate logical image.
it.each([
  { prune: 1, remaining: 1, renders: [81], bytes: 98 },
  { prune: 2, remaining: 0, renders: [81, 85], bytes: 151 },
])('prunes $prune tool-result images in TS order and measures both copies', ({ prune, remaining, renders, bytes }) => {
  const content = [image('YQ==')]
  const additionalContext = [image('YWJjZA==')]
  const event = {
    kind: 'tool-result', callId: 'call',
    message: { role: 'tool', content: [{ type: 'tool-result', callId: 'call', content }] },
    result: { content, additionalContext },
  }
  const seen: number[] = []
  const policy = resolveImageRetention({
    keepLatest: 0, placeholder(info) { seen.push(info.serializedBytes); return 'omitted' },
  })!
  const output = historyImages<{ event: unknown; metrics: unknown; serializedBytesDelta: number }>(
    'event', event, policy, prune,
  )
  const placeholder = [{ type: 'text', text: 'omitted' }]
  expect(countImages(event)).toBe(2)
  expect(countImages(output.event)).toBe(remaining)
  expect(seen).toEqual(renders)
  expect(output.metrics).toEqual({ imagesPruned: prune, bytesSaved: bytes })
  expect(output.serializedBytesDelta).toBe(bytes)
  expect(JSON.stringify(output.event)).toBe(JSON.stringify({
    kind: 'tool-result', callId: 'call',
    message: { role: 'tool', content: [{ type: 'tool-result', callId: 'call', content: placeholder }] },
    result: { content: placeholder, additionalContext: remaining ? additionalContext : placeholder },
  }))
})
