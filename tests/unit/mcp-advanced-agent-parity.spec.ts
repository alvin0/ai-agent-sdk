import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { callAgent, callRuntimeAgent } from '../../packages/mcp-server/src/server/advanced-calls.ts'

const path = new URL('../fixtures/parity/mcp/advanced-agent.json', import.meta.url)
const fixtures = JSON.parse(readFileSync(path, 'utf8')) as Array<{
  kind: 'runtime' | 'session'; mode: string; inputLimit: number; outputLimit: number; expected?: unknown
}>

it('replays MCP agent admission, result shaping and observer delivery from TypeScript', async () => {
  for (const fixture of fixtures) {
    const failure = new Error('fixture error')
    let calls = 0, observerReceivedOriginal = false
    const options = {
      name: 'fixture', version: '1',
      maxInputBytes: fixture.inputLimit, maxOutputBytes: fixture.outputLimit,
      onError(error: unknown) { observerReceivedOriginal = error === failure },
    }
    const context = {
      mcpReq: { id: 'fixture', signal: new AbortController().signal },
    } as Parameters<typeof callRuntimeAgent>[3]
    const args = { input: 'question' }
    const response = { text: 'résultat', runId: 'run', traceId: 'trace' }
    const definition = {
      name: 'fixture',
      agent: { id: 'original', async generate() {
        calls++
        if (fixture.mode === 'throw') throw failure
        return response
      } },
      async createSession() {
        return {
          definition: { id: fixture.mode === 'wrong' ? 'different' : 'original' }, conversationId: 'conversation',
          async run() {
            calls++
            return { text: response.text, outcome: fixture.mode === 'invalid' ? undefined : { kind: 'complete' } }
          },
        }
      },
    }
    const invocation = { definition, request: { era: 'modern' } }
    const result = fixture.kind === 'runtime'
      ? await callRuntimeAgent(options, definition as unknown as Parameters<typeof callRuntimeAgent>[1], args, context)
      : await callAgent(options, invocation as unknown as Parameters<typeof callAgent>[1], args, context)
    const expected = { calls, observerReceivedOriginal, result }
    expect(expected).toEqual(fixture.expected)
  }
})
