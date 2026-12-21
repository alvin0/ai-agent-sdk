import { expect, it } from 'vitest'
import { sessionSystemInstructions } from '../../../packages/core/src/internal/rust-host/agent-session-system-instructions.ts'
import { nextSessionCommand } from '../../../packages/core/src/internal/rust-host/run-publication.ts'

type Input = Parameters<typeof sessionSystemInstructions>[0]

it('reads the live team port before resolving the name and appends the overlay last', () => {
  const reads: string[] = []
  const input = {
    definition: {
      get instructions() { reads.push('base'); return 'A\ud800' },
      get id() { reads.push('id'); return 'lead' },
    },
    skills: undefined,
    team: {
      get team() {
        reads.push('team')
        return {
          get instructionsFor() {
            reads.push('method')
            return (name: string) => { reads.push(name); return 'B' }
          },
        }
      },
      get name() { reads.push('name'); return undefined },
    },
  } as unknown as Input
  expect(sessionSystemInstructions(input, 'C')).toBe('A\ud800\n\nB\n\nC')
  expect(reads).toEqual(['base', 'team', 'method', 'name', 'id', 'lead'])
})

it('propagates a team instruction exception by identity', () => {
  const reason = new Error('team closed')
  const input = {
    definition: { instructions: 'base' }, skills: undefined,
    team: { name: 'lead', team: { instructionsFor() { throw reason } } },
  } as unknown as Input
  let thrown: unknown
  try { sessionSystemInstructions(input) } catch (error) { thrown = error }
  expect(thrown).toBe(reason)
})

it('publishes final model accounting even when another receipt requests a sequence drain', () => {
  const eof = { kind: 'model', id: 4, chunks: [], eof: true } as const
  const finished = { ...eof, chunks: [] }
  const drain = { kind: 'failure', id: 3, error: 0, diagnostic: { type: 'Error', message: 'error' } } as const
  for (const replies of [[drain, finished], [finished, drain]]) {
    const effects = {
      retireToolTimers() {}, publishDetached() {}, stamp() {}, takeBackground() {},
      takeObservationReceipt: () => 'lease', modelReport: 'final',
      resume: (_: unknown, apply: (values: unknown) => unknown) => apply(replies),
    }
    expect(nextSessionCommand({ step: { effects: [] } } as unknown as Parameters<typeof nextSessionCommand>[0],
      effects as unknown as Parameters<typeof nextSessionCommand>[1]))
      .toMatchObject({ kind: 'resume', input: { replies, modelReport: 'final', providerSequence: 'lease' } })
  }
})
