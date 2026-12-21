import assert from 'node:assert/strict'
import { writeFileSync } from 'node:fs'
import { collect, factory, install, now, turn } from './common.mjs'
import { p1, cold } from './p1.mjs'
import * as stress from './stress.mjs'

const [lane, task, name, count, destination] = process.argv.slice(2)
assert.equal(process.env.ARCH16_GRANTED, 'yes', 'Run via run.mjs')
globalThis.fetch = () => { throw new Error('Network disabled in offline measurements') }

async function soak() {
  const create = factory(await install(lane))
  let turns = 0
  for (let i = 0; i < 100; i++) await turn(create)
  process.on('message', async ({ size, sample }) => {
    try {
      if (!size) {
        process.disconnect()
        return
      }
      const start = now()
      for (let i = 0; i < size; i++) await turn(create)
      turns += size
      const ms = now() - start
      process.send({ turns, ms, memory: sample ? await collect() : null })
    } catch (error) {
      console.error(error)
      process.exit(1)
    }
  })
  process.send({ turns, memory: await collect() })
}

if (task === 'soak') {
  await soak()
} else {
  const result = task === 'cold' ? await cold(lane)
    : task === 'p1' ? await p1(lane, name, Number(count))
    : await stress[task](await install(lane), lane)
  writeFileSync(destination, JSON.stringify(result) + '\n')
}
