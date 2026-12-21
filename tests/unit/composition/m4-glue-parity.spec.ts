import { expect, it } from 'vitest'
import recording from '../../fixtures/parity/composition/m4-glue.json'
import { replayCompositionGlue } from '../../fixtures/parity/composition/m4-glue.ts'

it('replays composition catalog, logging, event projection and native tool behavior', async () => {
  expect(await replayCompositionGlue()).toEqual(recording)
})
