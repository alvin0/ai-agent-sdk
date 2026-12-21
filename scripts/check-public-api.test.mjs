import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { fileURLToPath } from 'node:url'

test('only the reviewed extension passes against the original memory API', t => {
  const root = mkdtempSync(join(tmpdir(), 'api-parity-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const types = 'dist/agent/memory/persistence-types.d.ts'
  const current = readFileSync(new URL('../packages/core/' + types, import.meta.url), 'utf8')
  const original = current.replace("  readonly kind: 'team';\n  readonly namespace: string;\n} | {\n", '')
  assert.notEqual(current, original)
  function fixture(name) {
    const dir = join(root, name, 'packages/core')
    mkdirSync(join(dir, 'dist/agent/memory'), { recursive: true })
    mkdirSync(join(dir, 'dist/logging'))
    writeFileSync(join(dir, 'dist/logging/types.d.ts'), 'export interface SdkLogger {}')
    writeFileSync(join(dir, 'dist/agent/memory/memory.d.ts'), 'export interface AgentMemorySnapshot {}')
    writeFileSync(join(dir, 'package.json'), JSON.stringify({
      name: '@alvin0/ai-agent-sdk-core', type: 'module', exports: { '.': { types: './' + types, default: './index.js' } },
    }))
    writeFileSync(join(dir, 'index.js'), 'export {}')
    return source => writeFileSync(join(dir, types), source)
  }
  const before = fixture('before')
  const after = fixture('after')
  function check(source, expected) {
    after(source)
    const result = spawnSync(process.execPath, [
      fileURLToPath(new URL('./check-public-api.mjs', import.meta.url)), join(root, 'before'),
    ], { cwd: join(root, 'after'), encoding: 'utf8' })
    assert.equal(result.status, expected, result.stderr)
    if (expected) assert.match(result.stderr, /public declaration differs/)
  }
  before(original)
  check(current, 0)
  check(current.replace('namespace: string', 'namespace: number'), 1)
  check(current.replace('readonly logger: SdkLogger;', ''), 1)
  check(current + '\nexport type Surprise = string', 1)
  before(current)
  check(original, 1)
})
