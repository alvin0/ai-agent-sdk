import type { RuntimeAdapterRegistration } from "../../runtime/model-stream.ts"
import type { RegistryAdapterStore } from "../../runtime/registry-topology.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

type Installed = Uint32Array & { readonly 0: number; readonly 1: number }

interface NamedRegistryRoutes {
  identity(): string
  exchange(packet: string): Uint32Array
  get(name: string): number
  set(name: string): Installed
  remove(name: string): number
  ordered(): Uint32Array
}

function routeKey(route: string & { isWellFormed?(): boolean }): string {
  // The binding accepts Unicode strings. Preserve every JavaScript code unit in exceptional keys.
  const valid = route.isWellFormed?.() ?? !/[\uD800-\uDFFF]/u.test(route)
  return valid && !route.startsWith("\0") ? route : "\0" + JSON.stringify(route)
}

/** Rust owns route membership. The host only retains capabilities indexed by their registration token. */
export class RouteStore implements RegistryAdapterStore {
  private readonly topology: NamedRegistryRoutes
  private readonly registrations = new Map<number, RuntimeAdapterRegistration>()
  // A provider getter can supply an opaque identity after validation.
  private opaque?: Map<unknown, string>

  constructor(runtime: ReturnType<typeof requireRustRuntime>, readonly retry?: RuntimeAdapterRegistration["retryPolicy"]) {
    const { NamedRegistryRoutes } = runtime as typeof runtime & { NamedRegistryRoutes: new () => NamedRegistryRoutes }
    this.topology = new NamedRegistryRoutes()
  }

  private keyFor(route: unknown, install: true): string
  private keyFor(route: unknown, install: false): string | undefined
  private keyFor(route: unknown, install: boolean): string | undefined {
    if (typeof route === "string") return routeKey(route)
    const existing = this.opaque?.get(route)
    if (existing !== undefined || !install) return existing
    const name = this.topology.identity()
    this.opaque ??= new Map()
    this.opaque.set(route, name)
    return name
  }
  // Ask the same topology for duplicate checks and lookups, including
  // during reentrant metadata callbacks. Only Rust owns route membership.
  private lookup(route: string) {
    const key = this.keyFor(route, false)
    // Unassigned identities have no suffix. Literal NUL keys are escaped.
    return this.topology.get(key ?? "\0#")
  }
  exchange(owned: Set<string>, rows: RuntimeAdapterRegistration[], facts: number[]) {
    const previous = []
    for (const name of owned) previous.push(this.keyFor(name, false) ?? "")
    const incoming = []
    for (const row of rows) incoming.push(this.keyFor(row.provider.id, true))
    const slots = this.topology.exchange(JSON.stringify([previous, incoming, facts]))
    if (slots[0]) return slots[0]
    let cursor = 1
    for (const key of owned) {
      this.registrations.delete(slots[cursor++]!)
      if (typeof key !== "string" && !rows.some(row => row.provider.id === key)) this.opaque?.delete(key)
    }
    owned.clear()
    for (const row of rows) {
      const id = slots[cursor++]!
      this.registrations.delete(slots[cursor++]!)
      this.registrations.set(id, row)
      owned.add(row.provider.id)
    }
    return 0
  }
  get(route: string) { return this.registrations.get(this.lookup(route)) }
  has(route: string) { return this.lookup(route) !== 0 }
  set(route: string, registration: RuntimeAdapterRegistration) {
    const key = this.keyFor(route, true)
    const slot = this.topology.set(key)
    this.registrations.delete(slot[1])
    this.registrations.set(slot[0], registration)
  }
  delete(route: string) {
    const key = this.keyFor(route, false)
    if (key === undefined) return
    this.registrations.delete(this.topology.remove(key))
    if (typeof route !== "string") this.opaque?.delete(route)
  }
  values() {
    return Array.from(this.topology.ordered(), id => {
      const registration = this.registrations.get(id)
      if (registration === undefined) throw new Error("Missing registry capability")
      return registration
    })
  }
}

export function createNamedRegistryAdapterStore(): RouteStore {
  return new RouteStore(requireRustRuntime())
}
