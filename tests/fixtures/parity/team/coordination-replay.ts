import { TeamCoordination } from '../../../../packages/core/src/agent/team/team-coordination.ts'

export type CoordinationStep = { op: 'wait'; from: string; targets: string[] }
  | { op: 'release'; step: number } | { op: 'clear' }

export function coordinationSchedule(seed: number): CoordinationStep[] {
  const [a, b, c] = seed % 2 === 0 ? ['a', 'b', 'c'] : ['c', 'a', 'b']
  return [
    { op: 'wait', from: a!, targets: [b!, c!] },
    { op: 'wait', from: a!, targets: [b!] },
    { op: 'wait', from: b!, targets: [a!] },
    { op: 'wait', from: c!, targets: ['missing', a!] },
    { op: 'release', step: 0 },
    { op: 'wait', from: c!, targets: [a!] },
    { op: 'wait', from: b!, targets: [a!] },
    { op: 'release', step: 1 },
    { op: 'wait', from: b!, targets: [a!] },
    { op: 'clear' },
    { op: 'release', step: 5 },
    { op: 'wait', from: a!, targets: [c!] },
  ]
}

export function replayCoordination(steps: readonly CoordinationStep[]) {
  const graph = new TeamCoordination()
  const releases = new Map<number, () => void>()
  return steps.map((step, index) => {
    const lookups: string[] = []
    try {
      if (step.op === 'clear') graph.clear()
      else if (step.op === 'release') releases.get(step.step)?.()
      else releases.set(index, graph.beginWait(name => {
        lookups.push(name)
        if (name === 'missing') throw new Error('missing fixture member')
      }, step.from, step.targets))
      return { lookups, error: null }
    } catch (error) {
      const { name, code, message } = error as Error & { code?: string }
      return { lookups, error: { name, code: code ?? null, message } }
    }
  })
}
