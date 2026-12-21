import { NOOP_OBSERVATION_PORT } from '../../observation/port.ts'

// Only the runtime constructor registers ports, after it has copied the options.
// No user-supplied flags, getters or inherited properties grant this capability.
export const inactiveObservationPorts = new WeakSet<object>([NOOP_OBSERVATION_PORT])

/** Test the resolved port. Scope, correlation and delivery accounting still apply. */
export function isInactiveObservationPort(port: unknown): boolean {
  return port == null || (typeof port === 'object' && inactiveObservationPorts.has(port))
}
