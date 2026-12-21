// No timings. Pass an optional --host-pair archive root for historical builds.
// --fixture prints the three public JSON values for the one-turn test fixture.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { define, registry, text } from './arch16/common.mjs'
import { mixedRows } from './m3-mixed.mjs'
import { engineStarts, loadSdk } from './p1-agent-ab.mts'

globalThis.fetch = () => { throw Error('Offline workloads only') }
const [lane, root] = process.argv.slice(2)
assert(['typescript', 'native', 'wasm'].includes(lane))
const fixture = root === '--fixture'
const sdk = await loadSdk(lane, undefined, fixture ? undefined : root)
const history = new sdk.agent.History()
for (const event of mixedRows(fixture ? 1 : 2000)) history.append(event)
const session = define(sdk).createSession({ history, registry: registry(sdk, () => text()) })
const controller = new AbortController()
const run = session.run('Check.', { signal: controller.signal })
try {
  if (lane !== 'typescript') assert.equal(engineStarts.AgentSessionEngine, 1)
  const values = [history.snapshot(), history.entries(), history.surface()]
  if (fixture) process.stdout.write(JSON.stringify(values))
  else {
    const digest = value => createHash('sha256').update(JSON.stringify(value)).digest('hex')
    console.log(lane, root ?? 'local', ...values.map(digest), digest(values[0].entries))
  }
} finally {
  controller.abort()
  try { await assert.rejects(run, /aborted/i) } finally { await session.close() }
}
