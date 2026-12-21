// Run once per fresh process inside a quiet window. Same fixture as Arch16 cold.
import assert from 'node:assert/strict'
import { define, install, now, registry, text } from './arch16/common.mjs'

const [lane] = process.argv.slice(2)
globalThis.fetch = () => { throw new Error('Network disabled') }
const sdk = await install(lane)
const start = now()
const definition = define(sdk)
const defined = now()
const routes = registry(sdk, () => text())
const registered = now()

async function measure() {
  const before = now()
  const session = definition.createSession({ registry: routes })
  const opened = now()
  let finished
  try {
    const result = await session.run('Check.')
    assert.equal(result.text, 'OK')
    assert.equal(result.outcome.reason.kind, 'completed')
    finished = now()
  } finally {
    await session.close()
  }
  const closed = now()
  return { open: opened - before, run: finished - opened, close: closed - finished, total: closed - before }
}
const first = await measure()
const elapsed = now() - start
const second = await measure()
console.log(JSON.stringify({ lane, define: defined - start, routes: registered - defined, first, elapsed, second }))
