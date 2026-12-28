import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, readdirSync } from 'node:fs'
import { join, resolve } from 'node:path'

assert(process.argv.length === 3, 'Usage: node scripts/perf/product/prepare.mjs EMPTY_DIRECTORY')
const cwd = resolve(process.argv[2])
mkdirSync(cwd, { recursive: true })
assert.equal(readdirSync(cwd).length, 0, 'Use an empty directory for the baseline')
for (const file of ['package.json', 'package-lock.json']) {
  copyFileSync(new URL('./baseline/' + file, import.meta.url), join(cwd, file))
}
execFileSync('npm', ['ci', '--ignore-scripts', '--no-audit', '--no-fund', '--registry=https://registry.npmjs.org'],
  { cwd, stdio: 'inherit' })
