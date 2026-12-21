import { expect, it } from 'vitest'
import {
  countImages, resolveImageRetention, retainLatestImagesInMessages,
} from '../../packages/core/src/agent/history/image-retention.ts'
import type { Message } from '../../packages/core/src/message/index.ts'
import fixture from '../fixtures/parity/history/image-batch.json'

it.each(fixture.config.keepLatest.map((keepLatest, index) => ({ keepLatest, expected: fixture.outcomes[index] })))(
  'replays bulk retention with keepLatest $keepLatest',
  ({ keepLatest, expected }) => {
    const messages = Array.from({ length: fixture.config.count }, (_, index) => ({
      id: String(index), role: 'user', source: { kind: 'user' },
      content: index % fixture.config.every === 0
        ? [{ type: 'image', source: { kind: 'base64', mediaType: 'image/png', data: 'YQ==' } }]
        : [{ type: 'text', text: fixture.texts.before }],
    })) as unknown as Message[]
    let calls = 0
    const policy = resolveImageRetention({ keepLatest, placeholder() { calls++; return fixture.texts.placeholder } })!
    const result = retainLatestImagesInMessages(messages, policy)
    expect({
      calls, images: countImages(result.messages), metrics: result.metrics, delta: result.serializedBytesDelta,
      changed: result.messages.flatMap((message, index) => message === messages[index] ? [] : [index]),
    }).toEqual(expected)
  },
)
