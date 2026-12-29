import type { HttpTransportConnection } from './connection.ts'
import { resolveTransportLimits, type ResolvedTransportLimits } from './limits.ts'

export type Plan = {
  fields: Partial<HttpTransportConnection>; transport: ResolvedTransportLimits; keys: string[]
}
const installed = new WeakMap<object, Plan>()

/** Record only a fresh connection allocated by the configured adapter. */
export function keepLimits(connection: HttpTransportConnection, plan: Plan) {
  installed.set(connection, plan)
}

// A subclass can replace or edit the snapshot. Inspect only our own data descriptors.
// An accessor, inherited value or other change goes through normal ordered validation.
export function exchangeLimits(connection: HttpTransportConnection) {
  const plan = installed.get(connection)
  if (plan && matches(connection, plan)) return plan.transport
  return resolveTransportLimits(connection)
}

function matches(connection: HttpTransportConnection, plan: Plan) {
  for (const key of plan.keys) {
    const field = Object.getOwnPropertyDescriptor(connection, key)
    const expected = plan.fields[key as keyof ResolvedTransportLimits]
    if (!field) {
      if (expected !== undefined || key in connection) return false
    } else if (!('value' in field) || field.value !== expected) return false
  }
  return true
}
