import { expect, it } from 'vitest'
import recording from '../../fixtures/parity/composition/activation-cleanup.json'
import { activationCleanupScenario } from '../../fixtures/parity/composition/activation-cleanup.ts'

it('replays registration cleanup, thenable rejection and close report reuse', async () => {
  expect(await activationCleanupScenario()).toEqual(recording)
})
