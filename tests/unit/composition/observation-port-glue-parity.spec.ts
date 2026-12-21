import { expect, it } from 'vitest'
import recording from '../../fixtures/parity/composition/observation-port.json'
import { observationPortScenario } from '../../fixtures/parity/composition/observation-port.ts'

it('replays observation processing, reliable delivery and closed admission', async () => {
  expect(await observationPortScenario()).toEqual(recording)
})
