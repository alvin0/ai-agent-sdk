import { createHash } from 'node:crypto'
import { parseArgs } from 'node:util'
import { tasks, suites, type Suite, type Arm } from './tasks.ts'
export const arms: Arm[] = ['off', 'both', 'code-only']
export interface Slot {
  suite: Suite
  task: string
  arm: Arm
  repeat: number
}
export const identity = (s: Slot) => [s.suite, s.task, s.repeat, s.arm].join('/')
export function random(seed: number) {
  return () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 4294967296
}
const string = { type: 'string' } as const
function list<T extends string>(raw: string, allowed: readonly T[]) {
  const values = raw.split(',') as T[]
  if (values.some((v) => !allowed.includes(v)) || new Set(values).size !== values.length)
    throw Error('Invalid list: ' + raw)
  return values
}
function integer(raw: string, minimum: number) {
  const n = Number(raw)
  if (!Number.isSafeInteger(n) || n < minimum) throw Error('Invalid integer: ' + raw)
  return n
}
function schedule(selected: typeof tasks, requested: Arm[], repeats: number, seed: number) {
  const slots: Slot[] = []
  for (let repeat = 1; repeat <= repeats; repeat++) {
    for (const t of selected) {
      const order = requested.filter((a) => a !== 'both' || !['s3', 's5'].includes(t.suite))
      if (!order.length) throw Error('No eligible arm for ' + t.suite)
      const group = Math.floor((repeat - 1) / 2)
      const rng = random(
        createHash('sha256')
          .update([seed, t.suite, t.id, Math.floor(group / order.length)].join('/'))
          .digest()
          .readUInt32BE(),
      )
      for (let i = order.length - 1; i > 0; i--) {
        const j = Math.floor(rng() * (i + 1))
        ;[order[i], order[j]] = [order[j]!, order[i]!]
      }
      const shift = group % order.length
      order.push(...order.splice(0, shift))
      if (repeat % 2 === 0) order.reverse()
      slots.push(...order.map((arm) => ({ suite: t.suite, task: t.id, repeat, arm })))
    }
  }
  return slots
}
export function plan(argv: string[]) {
  const { values: v } = parseArgs({
    args: argv,
    options: {
      suite: { ...string, default: 's1' },
      arms: { ...string, default: 'off,both,code-only' },
      model: { ...string, default: 'gpt-6-luna' },
      effort: { ...string, default: 'medium' },
      repeats: { ...string, default: '1' },
      seed: { ...string, default: '260926' },
      'token-ceiling': string,
      'dry-run': { type: 'boolean' },
      tasks: string,
      out: string,
      resume: string,
      'infra-retries': { ...string, default: '0' },
    },
  })
  const model = v.model,
    effort = v.effort
  if (model !== 'gpt-6-luna' || effort !== 'medium') throw Error('Required: codex/gpt-6-luna medium')
  const seed = integer(v.seed, 0),
    repeats = integer(v.repeats, 1)
  const suite = list(v.suite, suites),
    requested = list(v.arms, arms)
  const cohort = tasks.filter((t) => suite.includes(t.suite))
  const ids =
    v.tasks &&
    list(
      v.tasks,
      cohort.map((t) => t.id),
    )
  const selected = cohort.filter((t) => !ids || ids.includes(t.id))
  const slots = schedule(selected, requested, repeats, seed)
  const ceiling = integer(v['token-ceiling'] ?? '150000', 1)
  if (v.resume && v.out) throw Error('--out and --resume are mutually exclusive')
  const infraRetries = integer(v['infra-retries'], 0)
  return {
    model, effort, seed, repeats, suites: suite, arms: requested, ceiling, slots, selected,
    dryRun: !!v['dry-run'], out: v.out, resume: v.resume, infraRetries,
    sessionCeiling: v['token-ceiling'] === undefined ? undefined : ceiling,
  }
}
export const estimateSource =
  'Tổng token/lượt kể cả cache, làm tròn theo task và arm. Spike D: FILTER, JOIN, CONTROL. ' +
  'Spike C: M1–M4, S-tickets, S-customers, L6, L8. Task mới lấy trung bình nhóm D tương ứng; ' +
  'MULTI-SOURCE dùng JOIN, S4 dùng CONTROL và S3 dùng toàn bộ D.'
const averages: Record<string, [number, number, number]> = {
  'FILTER-1': [16654, 2312, 1908],
  'FILTER-2': [14079, 2150, 1749],
  'JOIN-1': [15508, 4279, 4034],
  'JOIN-2': [13472, 4206, 3805],
  'CONTROL-1': [433, 1362, 963],
  'CONTROL-2': [1044, 1472, 1062],
  'CONTROL-3': [1045, 1565, 1105],
  M1: [21488, 16625, 3173],
  M2: [21522, 16630, 3178],
  M3: [21514, 16645, 3197],
  M4: [21510, 16642, 3188],
  'S-tickets': [13918, 16444, 3020],
  'S-customers': [13915, 16441, 3017],
  L6: [14378, 16675, 3214],
  L8: [14542, 16741, 3272],
}
export function estimate(s: Slot) {
  let group = [841, 1466, 1043]
  if (s.suite === 's3') group = [8891, 2478, 2089]
  else if (s.task.startsWith('FILTER')) group = [15367, 2231, 1829]
  else if (s.task.startsWith('JOIN') || s.task === 'MULTI-SOURCE') group = [14490, 4242, 3919]
  return (averages[s.task] ?? group)[arms.indexOf(s.arm)]!
}
