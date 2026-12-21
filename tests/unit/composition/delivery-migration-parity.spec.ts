import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { recordDeadlines } from '../../fixtures/parity/composition/deadline-replay.ts'
import { replayIntegrationEvidence } from '../../fixtures/parity/composition/integration-evidence-replay.ts'
import { replayDeliverySchedule } from '../../fixtures/parity/composition/delivery-schedule.ts'

it('replays the TypeScript recording of partial acknowledgments and retries', async () => {
  const fixture = new URL('../../fixtures/parity/composition/delivery-schedule.json', import.meta.url)
  expect(await replayDeliverySchedule()).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

it('replays the TypeScript recording of deadline boundaries', async () => {
  const fixture = new URL('../../fixtures/parity/composition/deadline-schedule.json', import.meta.url)
  expect(await recordDeadlines()).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

it('replays the TypeScript recording of integration evidence validation', () => {
  const fixture = new URL('../../fixtures/parity/composition/integration-evidence.json', import.meta.url)
  const { rows, outcomes } = JSON.parse(readFileSync(fixture, 'utf8'))
  expect(replayIntegrationEvidence(rows)).toEqual(outcomes)
})
