import { describe, expect, it } from 'vitest'
import { dedupeByContent, defaultFilePathFromTouch, renderInstructions } from '@alvin0/ai-agent-sdk-instructions-node'
import { resolveInstructionsConfig } from '../../packages/instructions-node/src/config.ts'
import fixture from '../fixtures/parity/instructions-node/render.json' with { type: 'json' }

describe('instructions-node TypeScript recording', () => {
  it('replays tool paths, deduplication and the byte budget', () => {
    const config = resolveInstructionsConfig(fixture.options, '/project')
    expect(fixture.touches.map(touch => defaultFilePathFromTouch(touch) ?? null)).toEqual(fixture.paths)
    const deduped = dedupeByContent(fixture.files)
    expect(deduped).toEqual(fixture.deduped)
    expect(renderInstructions(deduped, config)).toEqual(fixture.rendered)
  })
})
