import type { ManagedBinding } from "./run-team-admission.ts"

// Preserve object spread and the caller-visible array reduction.
export function leadLayers(order: ManagedBinding["leadLayers"], sources: Record<string, object>) {
  return order.reduce((result, key) => ({ ...result, ...sources[key] }), {})
}
