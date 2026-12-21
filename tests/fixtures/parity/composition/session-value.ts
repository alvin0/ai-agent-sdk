import { createRuntimeCompositionOwner } from '../../../../packages/core/src/composition/runtime/owner.ts'
import { ModelAdapter } from '../../../../packages/core/src/contract/adapter.ts'
import type { GenerateOptions } from '../../../../packages/core/src/contract/index.ts'
import type { StreamChunk } from '../../../../packages/core/src/stream/index.ts'

export async function replaySessionValue(): Promise<Record<string, unknown>> {
  let entered!: () => void
  const ready = new Promise<void>(resolve => { entered = resolve })
  class Adapter extends ModelAdapter {
    async *stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
      entered()
      await new Promise<void>(resolve => {
        if (options.signal?.aborted) resolve()
        else options.signal?.addEventListener('abort', () => resolve(), { once: true })
      })
    }
  }

  const owner = await createRuntimeCompositionOwner({ providers: [{
    kind: 'model-provider-plugin', apiVersion: 1, id: 'fixture', displayName: 'Fixture', routes: ['fixture'],
    defaultModel: { provider: 'fixture', id: 'gpt-6-luna' },
    setup(registrar) { registrar.registerAdapter(['fixture'], new Adapter()) },
  }] })
  try {
    const agent = owner.agent({ id: 'fixture-agent', instructions: 'Respond.', compaction: false })
    const session = agent.createSession({ conversationId: 'runtime-fixture' })
    const caller = new AbortController()
    const handle = session.stream('hello', { signal: caller.signal })
    await ready
    const running = session.isRunning
    const idleCaller = new AbortController()
    const abortedIdle = session.whenIdle(idleCaller.signal)
      .catch(error => ({ name: error.name, code: error.code }))
    const activeClose = await session.close().catch(error => ({ name: error.name, message: error.message }))
    const idle = session.whenIdle()
    idleCaller.abort()
    caller.abort()
    const report = await handle.report
    const result = await handle.result.catch(error => ({ name: error.name, code: error.code, report: error.report === report }))
    await idle
    const settled = !session.isRunning
    const close = session.close()
    const repeatedClose = close === session.close()
    await close
    let closed: unknown
    try { session.stream('after close') } catch (error) {
      const fault = error as Error & { code: string }
      closed = { name: fault.name, code: fault.code }
    }
    return { activeClose, abortedIdle: await abortedIdle, running, settled, repeatedClose, closed, status: report.status, result }
  } finally {
    await owner.close()
  }
}
