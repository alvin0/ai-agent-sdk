import { getRustRuntime, type RustRuntime } from '../internal/rust-runtime/index.ts'

export interface VectorValidationPolicy {
  readonly order: readonly number[] | Uint8Array
  readonly requiresArray: boolean
  readonly requiresFinite: boolean
  extentMatches(actual: unknown, expected: unknown): boolean
  integerIndex(index: unknown): boolean
}

const compatibility: VectorValidationPolicy = {
  order: [0, 1, 2, 3, 4],
  requiresArray: true,
  requiresFinite: true,
  extentMatches: (actual, expected) => actual === expected,
  integerIndex: index => Number.isInteger(index),
}

const installed = new WeakMap<RustRuntime, VectorValidationPolicy>()
const INVALID_INDEX = 1
const VALID_INDEX = 2

function numberRules(runtime: RustRuntime): Pick<VectorValidationPolicy, 'integerIndex' | 'extentMatches'> {
  const indexKinds = new Uint8Array(256)
  let matchedExtent: number | undefined
  return {
    extentMatches(actual, expected) {
      if (typeof actual !== 'number' || typeof expected !== 'number') return actual === expected
      if (actual === matchedExtent && expected === matchedExtent) return true
      const match = runtime.embeddingVectorNumberMatches(actual, expected)
      if (match) matchedExtent = actual
      return match
    },
    integerIndex(index) {
      if (typeof index !== 'number') return false
      const cached = indexKinds[index]
      if (cached !== undefined && cached !== 0) return cached === VALID_INDEX
      const valid = runtime.embeddingVectorNumberMatches(index)
      if (cached !== undefined) indexKinds[index] = valid ? VALID_INDEX : INVALID_INDEX
      return valid
    },
  }
}

export function vectorValidationPolicy(): VectorValidationPolicy {
  const runtime = getRustRuntime()
  if (runtime === undefined) return compatibility
  const prior = installed.get(runtime)
  if (prior !== undefined) return prior
  const plan = runtime.embeddingVectorPolicy()
  if (plan.length !== 6) throw new Error('Invalid embedding vector validation policy')
  const flags = plan[5]!
  const policy: VectorValidationPolicy = {
    order: plan.subarray(0, 5),
    requiresArray: (flags & 1) !== 0,
    requiresFinite: (flags & 2) !== 0,
    ...numberRules(runtime),
  }
  installed.set(runtime, policy)
  return policy
}
