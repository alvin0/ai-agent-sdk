import { configureCompactor } from "./session-compaction.ts"
import { initialize } from "./session-construction.ts"

const pendingSkillActivations = Object.freeze([])

/** Keep receiver identity and the public owner's live fields on the host.
 * The receiver also owns the bound effects installed during construction. */
export function createSessionReceiver<T extends object>(prototype: T, owner: object, open: unknown): T {
  return Object.create(prototype, {
    configureCompactor: { value: configureCompactor, configurable: true, writable: true },
    initialize: { value: initialize, configurable: true, writable: true },
    owner: { value: owner, configurable: true, writable: true },
    openHandle: { value: open, configurable: true, writable: true },
    active: { value: false, configurable: true, writable: true, enumerable: true },
    pendingSkillActivations: { value: pendingSkillActivations, configurable: true, writable: true, enumerable: true },
  }) as T
}
