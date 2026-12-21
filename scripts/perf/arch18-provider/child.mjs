import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { writeFileSync } from 'node:fs'
import { providers, setup } from './fixtures.mjs'

const [lane, group, mode, destination] = process.argv.slice(2)
const audit = mode === 'check'
const round = audit ? 0 : Number(mode)
const rows = []
let counts
if (audit) globalThis.countProvider = key => { if (counts) counts[key]++ }
const load = await setup(lane, group, audit)
async function sample(name, run) {
  if (audit) {
    counts = { entries: 0, encodes: 0, dispatches: 0, admissions: 0 }
    const output = await run()
    rows.push({ name, ...counts })
    counts = undefined
    return output
  }
  const before = process.threadCpuUsage()
  const start = performance.now()
  const output = await run()
  const wall = performance.now() - start
  const { user, system } = process.threadCpuUsage(before)
  rows.push({ name, wall, cpu: (user + system) / 1000 })
  return output
}
const hash = createHash('sha256')
if (group === 'provider') {
  const items = await providers()
  for (let i = 0; i < items.length; i++) {
    const [key, fn] = items[(round + i) % items.length]
    await sample(key, fn)
  }
} else {
  const { mcp, peerCase } = await import('../p3-boundary-ab.mts')
  for await (const job of mcp(load, /^mcp/)) {
    const peer = await peerCase(job.name)
    for (let i = 0; i < (audit ? 1 : 20); i++) {
      await job.prepare()
      await peer.prepare()
      let control = i % 2 ? await peer.run() : undefined
      const { output } = !audit && i < 5 ? await job.run() : await sample(job.name, () => job.run())
      control ??= await peer.run()
      await job.finish()
      if (job.distinct) await peer.finish()
      const { names, replies } = output
      assert.deepStrictEqual(control.output, { names, replies })
      hash.update(JSON.stringify(output))
    }
    if (!job.distinct) await peer.finish()
  }
  assert.equal(rows.length, audit ? 4 : 60)
}
writeFileSync(destination, JSON.stringify({ lane, group, mode, rows, digest: hash.digest('hex') }) + '\n')
