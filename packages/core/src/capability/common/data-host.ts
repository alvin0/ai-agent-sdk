import { leafPolicy, numberFact } from '../../internal/rust-host/leaf.ts'

/** Data fields never invoke accessors. Proxy reflection failures are handled by the caller. */
export function objectValue(value: unknown): object {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    throw new TypeError('Expected a composition data object')
  }
  return value
}

export function ownField(value: object, key: string, required = true): unknown {
  const descriptor = Object.getOwnPropertyDescriptor(value, key)
  if (descriptor === undefined) {
    if (!required) return undefined
    throw new TypeError('Required composition data field is absent')
  }
  if (!('value' in descriptor)) throw new TypeError('Composition metadata must not use accessors')
  return descriptor.value
}

export function boundedText(value: unknown, maxBytes: number): string {
  const text = typeof value === 'string' ? value : null
  leafPolicy('compositionText', [text, numberFact(maxBytes)])
  return value as string
}

export function arrayData(value: unknown, maxItems: number): readonly unknown[] {
  if (!Array.isArray(value)) throw new TypeError('Expected a composition data array')
  const observed = ownField(value, 'length')
  const length = leafPolicy<number>('compositionLength', [numberFact(observed), numberFact(maxItems)])
  const result: unknown[] = []
  for (let index = 0; index < length; index++) result.push(ownField(value, String(index)))
  return Object.freeze(result)
}

export function optionalAbortSignal(value: unknown): AbortSignal | undefined {
  if (value === undefined) return undefined
  if (!(value instanceof AbortSignal)) throw new TypeError('Invalid AbortSignal')
  return value
}

export function capturedMethod<Args extends readonly unknown[], Result>(
  receiver: object,
  key: string,
): (...args: Args) => Result {
  const method: unknown = Reflect.get(receiver, key)
  if (typeof method !== 'function') throw new TypeError('Required capability method is absent')
  return (...args: Args): Result => Reflect.apply(method, receiver, args) as Result
}

export function capturedOptionalMethod<Args extends readonly unknown[], Result>(
  receiver: object,
  key: string,
): ((...args: Args) => Result) | undefined {
  const method: unknown = Reflect.get(receiver, key)
  if (method === undefined) return undefined
  if (typeof method !== 'function') throw new TypeError('Optional capability method is invalid')
  return (...args: Args): Result => Reflect.apply(method, receiver, args) as Result
}
