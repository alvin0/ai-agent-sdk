import { expect, it } from 'vitest'
import fixture from '../../fixtures/parity/composition/runtime-team.json'
import { runtimeTeamScenario } from '../../fixtures/parity/composition/runtime-team.ts'

it('replays runtime team linking, projected events, and close', async () => {
  expect(await runtimeTeamScenario()).toEqual(fixture)
})
