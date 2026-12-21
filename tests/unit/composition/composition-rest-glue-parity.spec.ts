import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { recordPreflightGlue } from '../../fixtures/parity/composition/preflight-glue-replay.ts'
import { recordMemoryLoggerSnapshot } from '../../fixtures/parity/composition/memory-logger-snapshot-replay.ts'
import { recordEmbeddingCompositionCall } from '../../fixtures/parity/embedding/composition-call-replay.ts'
import { recordEmbeddingObservation } from '../../fixtures/parity/embedding/observation-glue-replay.ts'
import { recordEmbeddingRegistryGlue } from '../../fixtures/parity/embedding/registry-glue-replay.ts'
import { recordAssemblerGlue } from '../../fixtures/parity/stream/assembler-glue-replay.ts'

for (const [path, record] of [
  ['composition/preflight-glue', recordPreflightGlue],
  ['composition/memory-logger-snapshot', recordMemoryLoggerSnapshot],
  ['embedding/composition-call', recordEmbeddingCompositionCall],
  ['embedding/observation-glue', recordEmbeddingObservation],
  ['embedding/registry-glue', recordEmbeddingRegistryGlue],
  ['stream/assembler-glue', recordAssemblerGlue],
] as const) {
  it(`replays TypeScript ${path}`, async () => {
    const fixture = new URL(`../../fixtures/parity/${path}.json`, import.meta.url)
    expect(await record()).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
  })
}
