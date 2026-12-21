const pendingSkillActivations = Object.freeze([])

/** Keep receiver identity and the public owner's live fields on the host.
 * Only the associated Rust session methods drive initialization and reset. */
export function createSessionReceiver<T extends object>(prototype: T, owner: object, open: unknown): T {
  return Object.create(prototype, {
    owner: { value: owner, configurable: true, writable: true },
    openHandle: { value: open, configurable: true, writable: true },
    active: { value: false, configurable: true, writable: true, enumerable: true },
    pendingSkillActivations: { value: pendingSkillActivations, configurable: true, writable: true, enumerable: true },
  }) as T
}
