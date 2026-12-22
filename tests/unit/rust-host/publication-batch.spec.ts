import { expect, it } from 'vitest'
import { nextSessionCommand } from '../../../packages/core/src/internal/rust-host/run-publication.ts'
import { completeBatch } from '../../../packages/core/src/internal/rust-host/run-session-receipts.ts'
import type { RunEffects } from '../../../packages/core/src/internal/rust-host/run-commands.ts'

it('executes issued rows before synchronous completion and hands off only the reply tags', () => {
  const log: string[] = []
  const replies = [{ kind: 'failure', id: 1 }, { kind: 'model', id: 2, chunks: [], eof: true }]
  const effects = {
    signal: new AbortController().signal,
    complete: completeBatch,
    retireToolTimers() { log.push('retire') },
    projectProgramTools() { log.push('project') },
    publishDetached() { log.push('detach') },
    perform({ id }: { id: number }) { log.push('issue'); return replies[id - 1] },
    stamp() { log.push('stamp'); return {} },
    publicationScope(tags: string) { log.push(tags); return 'model' },
    takeBackground() { log.push('background') },
    takeObservationReceipt() { log.push('drain'); return 'lease' },
    modelReport: 'closed',
  } as unknown as RunEffects
  const result = nextSessionCommand({
    dispatch: 'apply', retireToolTimers: [1], modelToolSlots: [1], detachedAround: { id: 2, actions: [], done: false },
    step: { effects: [{ kind: 'pull', id: 1 }, { kind: 'pull', id: 2 }] },
  }, effects)
  expect(result).not.toBeInstanceOf(Promise)
  expect(result).toMatchObject({ kind: 'resume', input: { replies, modelReport: 'closed', providerSequence: 'lease' } })
  expect(log).toEqual(['retire', 'project', 'detach', 'issue', 'issue', 'stamp', 'failure,model:true,', 'background', 'drain'])
})

it('keeps abort before the dispatch boundary and waits for model metadata before draining', async () => {
  const log: string[] = []
  const effects = {
    signal: AbortSignal.abort(),
    complete: completeBatch,
    issueCapability() { throw new Error('must not dispatch after abort') },
    stamp() { log.push('stamp'); return {} },
    async interruptedModel() { await Promise.resolve(); log.push('metadata'); return { message: 'stop' } },
    takeObservationReceipt() { log.push('drain') },
    markModelDispatchAbort() { log.push('mark'); return true },
  } as unknown as RunEffects
  const pending = nextSessionCommand({ dispatch: 'capability', step: { effects: [{ kind: 'pull', id: 1 }] } }, effects)
  expect(log).toEqual(['stamp'])
  await expect(pending).resolves.toMatchObject({ kind: 'abort', input: { message: 'stop', beforeModelDispatch: true } })
  expect(log).toEqual(['stamp', 'metadata', 'drain', 'mark'])
})
