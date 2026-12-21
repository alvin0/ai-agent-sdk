import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { expect, it } from 'vitest'

it('replays loader selection, finalizer gating, and the original encoder input', () => {
  const replay = new URL('../fixtures/parity/runtime/loader-replay.mjs', import.meta.url)
  const fixture = new URL('../fixtures/parity/runtime/loader-js-glue.json', import.meta.url)
  const output = execFileSync(process.execPath, [
    '--experimental-transform-types', '--disable-warning=ExperimentalWarning', fileURLToPath(replay),
  ], { cwd: new URL('../../', import.meta.url), encoding: 'utf8' })
  expect(JSON.parse(output)).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
