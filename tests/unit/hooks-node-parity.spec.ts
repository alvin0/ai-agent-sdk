import type { HookInput } from '@alvin0/ai-agent-sdk-core/agent'
import { expect, it } from 'vitest'
import { exitTwoOutput, mapOutput, plainOutput, wireJson } from '../../packages/hooks-node/src/protocol.ts'
import fixture from '../fixtures/parity/hooks-node/protocol.json' with { type: 'json' }

it('replays the TypeScript hook wire and decision mapping', () => {
  const diagnostics: unknown[] = []
  expect(mapOutput('PreToolUse', fixture.input, diagnostic => diagnostics.push(diagnostic))).toEqual(fixture.output)
  expect(diagnostics).toEqual(fixture.diagnostics)
  expect(wireJson(fixture.fields as unknown as HookInput, '/project')).toBe(fixture.wire)
  expect(plainOutput('SessionStart', '\ufeff  context\n')).toEqual(fixture.plain)
  expect(exitTwoOutput('PreToolUse', 'exited')).toEqual(fixture.exit)
})
