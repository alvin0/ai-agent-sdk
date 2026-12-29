import type { ModelInvocationContext } from '@alvin0/ai-agent-sdk-core'
import { observeCredentialOperation } from '../observation/operations.ts'
import { policy } from '../transport/policy.ts'
import type { CredentialSource, AuthScheme, HttpProviderOptions, ResolvedAuth } from './http-options.ts'

interface AuthHost {
  readonly displayName: string
  readonly options: Pick<HttpProviderOptions<object>, 'auth'>
}
interface AuthScope {
  signal: AbortSignal | undefined
  context: ModelInvocationContext | undefined
}
interface AuthEffects {
  count: number
  scheme(index: unknown): Promise<number>
  collect(resolved: number[]): ResolvedAuth
}
interface Plan {
  field: 'token' | 'value'
  label: string
  target: 'headers' | 'query'
  name: string
  prefix: string
}
type RecordValues = Readonly<Record<string, string>>

/** Only names and opaque slot numbers are needed to resolve collisions. */
export function unionByName(entries: readonly RecordValues[], kind: 'header' | 'query param'): RecordValues {
  const values: string[] = []
  const layers = entries.map(entry =>
    Object.fromEntries(Object.entries(entry).map(([name, value]) => [name, values.push(value) - 1])))
  const selected = policy<Record<string, number>>('unionAuth', [layers, kind])
  return Object.fromEntries(Object.entries(selected).map(([name, index]) => [name, values[index]!]))
}

export async function credential(
  source: CredentialSource, displayName: string, label: string, { signal, context }: AuthScope,
): Promise<string> {
  const raw = typeof source === 'function' ? await source(signal, context) : source
  const value = raw.trim()
  let low = Infinity
  let high = -Infinity
  for (let i = 0; i < value.length; i++) {
    const code = value.charCodeAt(i)
    low = Math.min(low, code)
    high = Math.max(high, code)
  }
  policy('credentialFacts', [value.length ? [low, high] : null, displayName, label])
  return value
}

function observed<T>(scope: AuthScope, provider: string, task: () => Promise<T>): Promise<T> {
  return scope.context == null ? task() : observeCredentialOperation(scope.context, provider, 'resolve', task)
}

export async function authSchemeResolved(
  host: Pick<AuthHost, 'displayName'>, auth: AuthScheme, provider: string, scope: AuthScope,
): Promise<ResolvedAuth> {
  const kind = auth.kind
  if (kind === 'dynamic') {
    const headers = await observed(scope, provider,
      async () => await auth.resolve(scope.signal, scope.context, provider))
    return { headers, query: {} }
  }
  const data = auth as Partial<Record<Plan['field'], CredentialSource>> & { name?: string; label?: string }
  const plan = policy<Plan | null>('authPlan', [kind, data.name, data.label])
  if (!plan) return { headers: {}, query: {} }
  const value = await observed(scope, provider, () =>
    credential(data[plan.field]!, host.displayName, plan.label, scope))
  return { headers: {}, query: {}, [plan.target]: { [plan.name]: plan.prefix + value } }
}

export function authEffects(
  host: AuthHost, provider: string, signal: AbortSignal, context?: ModelInvocationContext,
): AuthEffects {
  const { auth } = host.options
  const schemes = Array.isArray(auth) ? auth : [auth as AuthScheme]
  const entries: ResolvedAuth[] = []
  return {
    count: schemes.length,
    async scheme(index) {
      const result = await authSchemeResolved(host, schemes[Number(index)], provider, { signal, context })
      return entries.push(result) - 1
    },
    collect(resolved) {
      const headers = unionByName(resolved.map(id => entries[id]!.headers), 'header')
      const query = unionByName(resolved.map(id => entries[id]!.query), 'query param')
      return { headers, query }
    },
  }
}
