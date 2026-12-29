import { expect, it } from 'vitest'
import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'

for (const requestTimeoutMs of [undefined, 60_000]) {
  it('waits for demand before pulling more bytes and releases a paused response with timeout ' +
    String(requestTimeoutMs), async () => {
    const trace: string[] = []
    const encoder = new TextEncoder()
    const adapter = openAiAdapter({
      api: 'chat-completions', apiKey: 'offline',
      ...(requestTimeoutMs === undefined ? {} : { requestTimeoutMs }),
      async fetch() {
        const bytes = new ReadableStream<Uint8Array>({
          pull(controller) {
            trace.push('read')
            const choices = [{ index: 0, delta: { content: 'part' } }]
            controller.enqueue(encoder.encode('data: ' + JSON.stringify({ choices }) + '\n\n'))
          },
          cancel() { trace.push('cancel') },
        }, { highWaterMark: 0 })
        return new Response(bytes, { headers: { 'content-type': 'text/event-stream' } })
      },
    })
    for await (const chunk of adapter.stream({ provider: 'openai', model: 'gpt-6-luna', messages: [] })) {
      trace.push(chunk.type)
      await Promise.resolve()
      if (trace.length >= 5) break
    }
    expect(trace).toEqual(['read', 'read', 'block-start', 'text-delta', 'read', 'text-delta', 'cancel'])
  })
}
