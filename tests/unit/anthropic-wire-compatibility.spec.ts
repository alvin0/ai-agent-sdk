import { expect, it } from 'vitest'
import { createTextMessage } from '@alvin0/ai-agent-sdk-core'
import {
  DEFAULT_THINKING_BUDGETS, serializeAnthropicRequest,
} from '@alvin0/ai-agent-sdk-protocol-anthropic-messages'
import { providerRequest } from './fixtures.ts'

it('serializes messages supplied by accessors and preserves schema contents', () => {
  const order: string[] = []
  const observedMessage = (text: string) => {
    const original = createTextMessage(text)
    return {
      ...original,
      get role() { order.push(`role ${text}`); return original.role },
      get content() { order.push(`content ${text}`); return original.content },
    }
  }
  const schema = { type: 'object' } as const
  const body = serializeAnthropicRequest(providerRequest({
    messages: [observedMessage('first'), observedMessage('second')],
    outputFormat: { type: 'json_schema', name: 'answer', schema },
  }), { budgets: DEFAULT_THINKING_BUDGETS })
  expect(order.sort()).toEqual(['content first', 'content second', 'role first', 'role second'])
  expect(body.messages).toEqual([{ role: 'user', content: [
    { type: 'text', text: 'first' }, { type: 'text', text: 'second' },
  ] }])
  expect(body.output_config?.format?.schema).toEqual(schema)
})
