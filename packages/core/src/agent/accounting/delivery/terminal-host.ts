import { requireRustRuntime } from '../../../internal/rust-runtime/index.ts'
import { observationPacket } from '../../../internal/rust-host/plain.ts'
import { deepFreeze } from '../../../primitives/freeze.ts'
import { DeliveryDataError } from './data-error.ts'

const prepared = new WeakMap<object, number>()
const { parse } = JSON

function project(host: object, operation: string, args: readonly unknown[]) {
  return requireRustRuntime().coreJsGlue('terminalAccounting', [operation, host, ...args])
}

function delivery(host: object, input: unknown) {
  const packet = observationPacket(input)
  if (packet !== undefined) {
    const text = project(host, 'deliveryPacket', [packet])
    if (typeof text === 'string') return deepFreeze(parse(text))
  }
  return project(host, 'delivery', [input])
}

function bytes(record: object) {
  const count = prepared.get(record)
  if (count === undefined) throw new DeliveryDataError()
  return count
}

function report(host: object, record: object, summary: unknown) {
  bytes(record)
  try {
    const result = { ...record }
    return Object.freeze(Object.assign(result, { delivery: delivery(host, summary) }))
  } catch { throw new DeliveryDataError() }
}

/** Only records returned by Rust own the size proof. Never attach it to a caller object. */
export function deliveryHost<T>(operation: string, host: object, ...args: unknown[]): T {
  const input = args[0] as object
  switch (operation) {
    case 'terminal': {
      const [record, size] = project(host, operation, args) as [object, number]
      prepared.set(record, size)
      return record as T
    }
    case 'isPrepared': return prepared.has(input) as T
    case 'preparedBytes': return bytes(input) as T
    case 'delivery': return delivery(host, input) as T
    case 'withDelivery': return report(host, input, args[1]) as T
    default: return project(host, operation, args) as T
  }
}
