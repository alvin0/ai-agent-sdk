import { assertAttemptRouting } from './attempt-routing.js'
import { assertContextSection } from './context-section.js'
import { assertEmbeddingConcurrency } from './embedding-concurrency.js'
import { assertImageRetention } from './image-retention.js'
import { assertRuntimeLifecycle } from './runtime-lifecycle.js'
import { assertBlockProjection } from './block-projection.js'
import { assertSessionSteering } from './session-steering.js'
import { assertSessionTerminalClaim } from './session-terminal.js'
import { assertTeamInterop } from './team-interop.js'
import { assertToolStream } from './tool-stream.js'
import { assertUsageCounters } from './usage-counters.js'

export async function assertRuntimeContracts(sdk, agent) {
  assertBlockProjection(sdk)
  assertUsageCounters(sdk, agent)
  assertImageRetention(sdk, agent)
  await assertContextSection(sdk, agent)
  await assertEmbeddingConcurrency(sdk)
  await assertAttemptRouting(sdk)
  await assertRuntimeLifecycle(sdk)
  await assertSessionSteering(sdk)
  await assertSessionTerminalClaim(sdk)
  await assertToolStream(sdk)
  await assertTeamInterop(sdk, agent)
  return true
}
