import assert from 'node:assert/strict'
import { pathToFileURL } from 'node:url'

const [entry, rounds, blockCount, deltasPerBlock] = process.argv.slice(2)
if (entry === undefined || process.argv.length !== 6) {
  throw new Error(
    'Usage: node --expose-gc scripts/benchmark-rust-block-assembly.mjs <entry> <rounds> <blocks> <deltas>',
  )
}

function count(value) {
  const result = Number(value)
  if (!Number.isSafeInteger(result) || result < 1) throw new Error(`Expected a positive integer, got ${value}`)
  return result
}

const { BlockAssembler } = await import(pathToFileURL(entry).href)
const size = count(blockCount)
const deltaCount = count(deltasPerBlock)
const iterations = count(rounds)
const fixture = []
const blocks = []
for (let index = size - 1; index >= 0; index--) {
  for (let delta = 0; delta < deltaCount; delta++) {
    fixture.push({ type: 'text-delta', index, text: 'delta-\ud800-' + delta })
  }
  const block = { type: 'text', text: 'complete-\udc00-' + index }
  blocks.push(block)
  fixture.push({ type: 'block-end', index, block })
  fixture.push({ type: 'text-delta', index, text: 'ignored' })
}

function assemble() {
  const assembler = new BlockAssembler()
  for (const chunk of fixture) assembler.push(chunk)
  return assembler.blocks()
}

const warm = assemble()
assert.equal(warm.length, blocks.length)
for (const [index, block] of blocks.entries()) assert.equal(warm[index], block)
for (let index = 0; index < 300; index++) assemble()

const durations = []
const cpuDurations = []
for (let sample = 0; sample < 7; sample++) {
  globalThis.gc?.()
  const cpuStart = process.cpuUsage()
  const start = performance.now()
  let assembledBlocks = 0
  for (let index = 0; index < iterations; index++) assembledBlocks += assemble().length
  assert.equal(assembledBlocks, iterations * blocks.length)
  durations.push(performance.now() - start)
  const cpu = process.cpuUsage(cpuStart)
  cpuDurations.push((cpu.user + cpu.system) / 1000)
}
durations.sort((left, right) => left - right)
cpuDurations.sort((left, right) => left - right)
console.log(JSON.stringify({
  iterations, blocks: size, deltasPerBlock: deltaCount, chunks: fixture.length,
  medianMs: durations[3], minMs: durations[0], maxMs: durations[6],
  medianCpuMs: cpuDurations[3], minCpuMs: cpuDurations[0], maxCpuMs: cpuDurations[6],
}))
