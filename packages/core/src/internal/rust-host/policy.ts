type Fault = { readonly code?: string; readonly name?: string; readonly type?: string; readonly message: string;
  readonly handle?: number }
export type PolicyFault = Fault & { readonly name: string }
type Effect<Payload> = (kind: string, payload: Payload) => unknown
export type SyncPolicy = (operation: string, input: string, effect: (kind: string, payload: string) => string) => string

const { parse, stringify } = JSON
const builtins = new Map<string, ErrorConstructor>([['TypeError', TypeError], ['RangeError', RangeError]])

/** JSON.stringify erases the sign of zero. Keep it on scalar inputs and effect replies. */
export function policyInput(input: unknown): string {
  return Object.is(input, -0) ? '-0.0' : stringify(input) ?? 'null'
}

/** Decode the two existing reply encodings with one call-local error registry. */
function invoke<T, Payload, F extends Fault>(
  binding: SyncPolicy, operation: string, input: unknown, dispatch: Effect<Payload> | undefined,
  legacy: boolean, rehydrate?: (error: F) => unknown,
): T {
  const errors: unknown[] = []
  const reply = parse(binding(operation, policyInput(input), (kind, payload) => {
    try {
      const value = dispatch?.(kind, parse(payload) as Payload)
      return Object.is(value, -0) ? '{"value":-0.0}' : stringify({ value })
    } catch (error) { return stringify({ [legacy ? 'handle' : 'throw']: errors.push(error) - 1 }) }
  })) as { value?: T; error?: F; Ok?: T; Err?: F }
  const fault = legacy ? reply.Err : reply.error
  if (fault === undefined) return (legacy ? reply.Ok : reply.value) as T
  if (fault.handle !== undefined) throw errors[fault.handle]
  const { name = fault.type, message } = fault
  const Constructor = builtins.get(name!)
  const restored = rehydrate?.(fault)
  if (restored != null) throw restored
  const error = new (Constructor ?? Error)(message)
  if (fault.code !== undefined) Object.assign(error, { code: fault.code })
  throw error
}

export function callSyncEffect<T, Payload = unknown, F extends Fault = Fault>(
  binding: SyncPolicy, operation: string, input: unknown, dispatch?: Effect<Payload>,
  rehydrate?: (error: F) => unknown,
): T {
  return invoke(binding, operation, input, dispatch, false, rehydrate)
}

export function runRustPolicy<T>(
  binding: SyncPolicy, operation: string, input: unknown, dispatch?: Effect<unknown>,
  rehydrate?: (fault: PolicyFault) => unknown,
): T {
  return invoke(binding, operation, input, dispatch, true, rehydrate)
}
