import { queueBindings } from "./run-team-setup-batch.ts"
import { steeringScope, controlWaitScope } from "./run-team-scopes.ts"
import { waitForHost } from "./run-host-wait.ts"
import { waitDeadline } from "./run-team-limits.ts"

export const waitHost = {
  steeringScope, controlWaitScope, waitForHost, waitDeadline,
  setupWait: () => queueBindings().setupWait,
  newSteering: () => new AbortController(),
}
