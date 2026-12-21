import { resolveRetryPolicy } from '@alvin0/ai-agent-sdk-core'
import { expect, it } from 'vitest'
import { withTransportSession } from '../../../packages/provider-http/src/transport/session.ts'
import { replayRawSession } from '../../fixtures/parity/provider-http/raw-session-replay.ts'
import recorded from '../../fixtures/parity/provider-http/raw-session.json'

it('replays the raw session response, demand, and attempt evidence recorded in TypeScript', async () => {
  expect(await replayRawSession(withTransportSession, resolveRetryPolicy)).toEqual(recorded)
})
