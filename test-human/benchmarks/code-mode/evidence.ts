import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, readdirSync, writeFileSync, appendFileSync, openSync, closeSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { requireIntegrityEntries } from '../../evaluation/integrity.ts'
import { isDeepStrictEqual } from 'node:util'
import { identity, type plan, type Slot } from './plan.ts'
import type { Row } from './attempt.ts'
export const base = 'test-human/benchmarks/code-mode'
const hash = (bytes: Buffer | string) => createHash('sha256').update(bytes).digest('hex')
export function json(dir: string, file: string, data: unknown) {
  writeFileSync(join(dir, file), JSON.stringify(data, null, 2) + '\n')
}
type Plan = ReturnType<typeof plan>
interface Session {
  startedAt: string
  revision: string
  hashes: Record<string, string>
  slots: Slot[]
  stop?: string
}
type Manifest = Pick<Plan, 'model' | 'effort' | 'seed' | 'repeats' | 'ceiling' | 'slots'> &
  Partial<Pick<Plan, 'suites' | 'arms'>> & {
    phase: string
    provider: string
    hashes: Record<string, string>
    fixtureSha256: string
    sessions?: Session[]
  }
const revision = () => execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim()
function sourceFiles() {
  return [
    ...readdirSync(base)
      .filter((f) => /\.(ts|json|md)$/.test(f))
      .map((f) => `${base}/${f}`),
    'test-human/spikes/code-mode/b/fixture.ts',
    'test-human/spikes/code-mode/c/fixture.ts',
    ...['ptc-integrity', 'prepare-ptc'].map((f) => 'test-human/spikes/' + f + '.ts'),
    ...['paired-tools', 'cases', 'grading', 'integrity', 'bundle-statistics'].map(
      (f) => 'test-human/evaluation/' + f + '.ts',
    ),
    'pnpm-lock.yaml',
  ]
}

function hashesOf(files: string[]) {
  return Object.fromEntries(files.map((f) => [f, hash(readFileSync(f))]))
}
function fixtures(p: Plan) {
  return p.selected.map((t) => ({
    suite: t.suite, id: t.id, prompt: t.prompt, expected: t.expected, ...(t.neutral ? { neutral: t.neutral } : {}),
  }))
}
export function freeze(dir: string, p: Plan, phase: string) {
  mkdirSync(dirname(dir), { recursive: true })
  mkdirSync(dir)
  const files = sourceFiles()
  const archive = openSync(join(dir, 'sources.tar.gz'), 'w')
  try {
    execFileSync('tar', ['-czf', '-', ...files], { stdio: ['ignore', archive, 'pipe'] })
  } finally {
    closeSync(archive)
  }
  const hashes = hashesOf(files)
  json(dir, 'fixtures.json', fixtures(p))
  const { selected: _selected, ...config } = p
  json(dir, 'manifest.json', {
    ...config,
    phase,
    provider: phase === 'offline' ? 'fixture' : 'codex',
    revision: revision(),
    node: process.version,
    hashes,
    fixtureSha256: hash(readFileSync(join(dir, 'fixtures.json'))),
  })
  writeFileSync(join(dir, 'runs.jsonl'), '')
}
export function retain(dir: string, row: Row) {
  appendFileSync(join(dir, 'runs.jsonl'), JSON.stringify(row) + '\n')
}
export function seal(dir: string, stop: string) {
  json(dir, 'summary.json', { stop })
  const files = ['manifest.json', 'fixtures.json', 'runs.jsonl', 'summary.json', 'sources.tar.gz']
  json(dir, 'SHA256SUMS.json', Object.fromEntries(files.map((f) => [f, hash(readFileSync(join(dir, f)))])))
}
export function load(dir: string) {
  const read = (file: string) => readFileSync(join(dir, file), 'utf8')
  const hashes = JSON.parse(read('SHA256SUMS.json')) as Record<string, string>
  const files = ['manifest.json', 'fixtures.json', 'runs.jsonl', 'summary.json', 'sources.tar.gz']
  requireIntegrityEntries(hashes, files)
  for (const f of files) if (hash(readFileSync(join(dir, f))) !== hashes[f]) throw Error('Hash mismatch: ' + f)
  const manifest = JSON.parse(read('manifest.json')) as Manifest
  if (manifest.fixtureSha256 !== hashes['fixtures.json']) throw Error('Fixture mismatch')
  const rows = read('runs.jsonl')
    .split('\n')
    .filter(Boolean)
    .map((l) => JSON.parse(l) as Row)
  const expected = new Set(manifest.slots.map(identity))
  if (expected.size !== manifest.slots.length || rows.some((r) => !expected.has(identity(r))))
    throw Error('Slot mismatch')
  const stop = manifest.sessions?.at(-1)?.stop ?? String(JSON.parse(read('summary.json')).stop)
  return { manifest, rows, stop }
}

function verifyResumeConfig(manifest: Manifest, p: Plan) {
  for (const key of ['model', 'effort', 'seed', 'repeats', 'slots', 'suites', 'arms'] as const) {
    // Legacy manifests encode their suite and arm selection in the ordered schedule.
    if ((key === 'suites' || key === 'arms') && manifest[key] === undefined) continue
    if (!isDeepStrictEqual(manifest[key], p[key])) throw Error('Config mismatch: ' + key)
  }
  if (manifest.provider !== 'codex') throw Error('Config mismatch: provider')
  if (hash(JSON.stringify(fixtures(p), null, 2) + '\n') !== manifest.fixtureSha256) throw Error('Fixture mismatch')
}

export function resumePlan(dir: string, p: Plan) {
  const { manifest, rows, stop } = load(dir)
  verifyResumeConfig(manifest, p)
  const hashes = hashesOf(sourceFiles())
  for (const file of Object.keys(hashes)) {
    const fixture = /fixture\.ts$|ptc-v1\.json$|tasks\.ts$|evaluation\/(cases|grading|paired-tools)\.ts$/.test(file)
    if (fixture && hashes[file] !== manifest.hashes[file]) throw Error('Fixture mismatch: ' + file)
  }
  const ledgerMismatch = /Wire\/SDK token totals differ|Provider usage exceeded request reservation/.test(stop)
  if (ledgerMismatch || rows.some((r) => r.effects)) throw Error('Unsafe resume: ' + stop)
  const latest = new Map(rows.map((row) => [identity(row), row]))
  const slots = manifest.slots.filter((s) => !latest.has(identity(s)) || latest.get(identity(s))!.status === 'infra')
  const spent = rows.reduce((n, r) => n + (r.budgetTokens ?? knownTokens(r)), 0)
  const ceiling = Math.min(manifest.ceiling, spent + (p.sessionCeiling ?? manifest.ceiling))
  return { slots, spent, ceiling, manifest, hashes }
}
export function knownTokens(row: Row) {
  return row.rounds.reduce((n, r) => n + (r?.total ?? 0), 0)
}
export function startResume(dir: string, state: ReturnType<typeof resumePlan>) {
  const startedAt = new Date().toISOString()
  const session: Session = { startedAt, revision: revision(), hashes: state.hashes, slots: [] }
  state.manifest.sessions ??= []
  state.manifest.sessions.push(session)
  const save = () => json(dir, 'manifest.json', state.manifest)
  save()
  return {
    record(slot: Slot) {
      session.slots.push(slot)
      save()
    },
    end(stop: string) {
      session.stop = stop
      save()
    },
  }
}
