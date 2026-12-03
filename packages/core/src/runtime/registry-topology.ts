import { getPersistentRustRuntime, type RegistryTopology } from '../internal/rust-runtime/index.ts'
import type { RuntimeAdapterRegistration } from './model-stream.ts'

export interface RegistryAdapterStore {
  get(route: string): RuntimeAdapterRegistration | undefined
  has(route: string): boolean
  set(route: string, registration: RuntimeAdapterRegistration): void
  delete(route: string): void
  values(): Iterable<RuntimeAdapterRegistration>
}

/** Rust holds the ordered occupancy index. The host interns route keys and
 * retains registrations because adapters and JS metadata can carry identity. */
class RustRegistryAdapters implements RegistryAdapterStore {
  private readonly keys = new Map<string, number>()
  private readonly objects = new Map<number, RuntimeAdapterRegistration>()
  private readonly free: number[] = []
  private next = 1

  constructor(private readonly topology: RegistryTopology) {}

  private allocate(): number { return this.free.pop() ?? this.next++ }

  get(route: string): RuntimeAdapterRegistration | undefined {
    const key = this.keys.get(route)
    return key === undefined ? undefined : this.objects.get(this.topology.get(key))
  }

  has(route: string): boolean {
    const key = this.keys.get(route)
    return key !== undefined && this.topology.get(key) !== 0
  }

  set(route: string, registration: RuntimeAdapterRegistration): void {
    let key = this.keys.get(route)
    if (key === undefined) {
      key = this.allocate()
      this.keys.set(route, key)
    }
    const token = this.allocate()
    const previous = this.topology.set(key, token)
    this.objects.set(token, registration)
    if (previous !== 0) {
      this.objects.delete(previous)
      this.free.push(previous)
    }
  }

  delete(route: string): void {
    const key = this.keys.get(route)
    if (key === undefined) return
    const removed = this.topology.remove(key, 0)
    if (removed === 0) return
    this.keys.delete(route)
    this.objects.delete(removed)
    this.free.push(key, removed)
  }

  *values(): Iterable<RuntimeAdapterRegistration> {
    for (const token of this.topology.ordered()) {
      yield this.objects.get(token)!
    }
  }
}

export function createRegistryAdapterStore(): RegistryAdapterStore {
  const runtime = getPersistentRustRuntime()
  return runtime === undefined
    ? new Map<string, RuntimeAdapterRegistration>()
    : new RustRegistryAdapters(new runtime.RegistryTopology())
}
