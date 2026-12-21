import { expect, it } from 'vitest'
import { runProviderConformanceSuite, ProviderConformanceError } from '../../packages/testkit/src/provider/runner.ts'
import type { ProviderConformanceCaseInput } from '../../packages/testkit/src/provider/types.ts'
import fixture from '../fixtures/parity/testkit/schedule.json'

it('replays the TypeScript conformance schedule when the fixture fails', async () => {
  const input: ProviderConformanceCaseInput[] = []
  const pending = runProviderConformanceSuite({ create(value) {
    input.push(value)
    throw new Error(value.privateSentinel)
  } })
  await expect(pending).rejects.toBeInstanceOf(ProviderConformanceError)
  await expect(pending).rejects.toMatchObject({ report: fixture.report, message: fixture.message })
  expect(input).toEqual(fixture.input)
})
