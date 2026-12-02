import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, readdirSync, writeFileSync, appendFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { requireIntegrityEntries } from '../../evaluation/integrity.ts'
import type { plan, Slot } from './plan.ts'
import type { Row } from './attempt.ts'
export const base = 'test-human/benchmarks/code-mode'
const hash = (bytes: Buffer | string) => createHash('sha256').update(bytes).digest('hex')
export function json(dir: string, file: string, data: unknown) {
  writeFileSync(join(dir, file), JSON.stringify(data, null, 2) + '\n')
}
export function freeze(dir: string, p: ReturnType<typeof plan>, phase: string) {
  mkdirSync(dirname(dir), { recursive: true })
  mkdirSync(dir)
  const files = [
    ...readdirSync(base)
      .filter((f) => /\.(ts|json|md)$/.test(f))
      .map((f) => join(base, f)),
    'test-human/spikes/code-mode/b/fixture.ts',
    'test-human/spikes/code-mode/c/fixture.ts',
    ...['ptc-integrity', 'prepare-ptc'].map((f) => 'test-human/spikes/' + f + '.ts'),
    ...['paired-tools', 'cases', 'grading', 'integrity', 'bundle-statistics'].map(
      (f) => 'test-human/evaluation/' + f + '.ts',
    ),
    'pnpm-lock.yaml',
  ]
  execFileSync('tar', ['-czf', join(dir, 'sources.tar.gz'), ...files])
  const hashes = Object.fromEntries(files.map((f) => [f, hash(readFileSync(f))]))
  json(
    dir,
    'fixtures.json',
    p.selected.map((t) => ({
      suite: t.suite,
      id: t.id,
      prompt: t.prompt,
      expected: t.expected,
      ...(t.neutral ? { neutral: t.neutral } : {}),
    })),
  )
  const { selected: _selected, ...config } = p
  json(dir, 'manifest.json', {
    ...config,
    phase,
    provider: phase === 'offline' ? 'fixture' : 'codex',
    revision: execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim(),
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
  const manifest = JSON.parse(read('manifest.json')) as {
    phase: string
    slots: Slot[]
    seed: number
    fixtureSha256: string
  }
  if (manifest.fixtureSha256 !== hashes['fixtures.json']) throw Error('Fixture mismatch')
  const rows = read('runs.jsonl')
    .split('\n')
    .filter(Boolean)
    .map((l) => JSON.parse(l) as Row)
  return { manifest, rows, stop: String(JSON.parse(read('summary.json')).stop) }
}
