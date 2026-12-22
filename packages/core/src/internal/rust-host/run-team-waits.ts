import { queueBindings } from "./run-team-setup-batch.ts"
import { steeringScope, controlWaitScope } from "./run-team-scopes.ts"
import { waitForHost } from "./run-host-wait.ts"
import { waitDeadline } from "./run-team-limits.ts"

export const waitHost = {
  steeringScope, controlWaitScope, waitForHost, waitDeadline,
  mapTargets: (ids: number[], read: (id: number) => unknown) => ids.map(id => read(id)),
  liveTargets: (handles: unknown[]) => handles.map(handle => handle !== undefined),
  setupWait: () => queueBindings().setupWait,
  newSteering: () => new AbortController(),
}
