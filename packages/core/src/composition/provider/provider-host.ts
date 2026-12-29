import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import { arrayData, capturedMethod, objectValue, ownData } from '../common/data.ts'
import { checkPreflightAbort, invalidPreflight } from '../common/errors.ts'
import { identitySweep, identityValue, MethodCapture } from '../common/identity.ts'
import { COMPOSITION_LIMITS } from '../common/config.ts'
import { captureModelTarget } from './model-selection.ts'
import type { CapturedProvider, ProviderMetadata } from './types.ts'
import type { ProviderIdentityPlan } from './preflight.ts'

const methods = new MethodCapture<ProviderIdentityPlan, CapturedProvider>()

export function providerMetadata(source: object) {
  const row = compositionPolicy<ProviderMetadata>('providerMetadata', 0, (kind, payload) => {
    if (kind === 'defaultModel') {
      const target = ownData(source, kind, false)
      return target === undefined ? null : captureModelTarget(target, false)
    }
    const [, field] = payload as [number, string]
    const value = ownData(source, field, field !== 'family')
    if (field === 'routes') return arrayData(value, COMPOSITION_LIMITS.routesPerProvider).map(identityValue)
    if (field === 'family' && value === null) return false
    return identityValue(value)
  }, () => invalidPreflight())
  Object.freeze(row.routes)
  if (row.defaultModel) Object.freeze(row.defaultModel)
  return Object.freeze(row)
}

export function providerPlan(providers: readonly ProviderMetadata[], sources: readonly object[], selected?: string) {
  const rows = Object.freeze([...providers])
  const extra = selected === undefined ? {} : { defaultProvider: selected }
  return methods.remember(Object.freeze({ providers: rows, ...extra }), [...sources])
}

class Sources {
  private sources: object[] = []
  private metadata: ProviderMetadata[] = []

  constructor(private readonly input: unknown, private readonly signal?: AbortSignal) {}

  private field(kind: string, index: number) {
    if (kind === 'providers') {
      this.sources = arrayData(this.input, index).map(value => objectValue(value))
      return this.sources.length
    }
    const source = this.sources[index]!
    if (kind === 'metadata') return this.metadata[index] = providerMetadata(source)
    return identityValue(ownData(source, kind, false))
  }

  read(kind: string, payload: unknown, whole: boolean) {
    if (kind === 'checkAbort') return checkPreflightAbort(this.signal)
    try { return this.field(kind, payload as number) }
    catch {
      if (kind === 'providers' || !whole) {
        checkPreflightAbort(this.signal)
        throw invalidPreflight()
      }
      if (kind === 'metadata') checkPreflightAbort(this.signal)
      return null
    }
  }

  select(indices: number[]): [ProviderMetadata[], object[]] {
    return [indices.map(index => this.metadata[index]!), indices.map(index => this.sources[index]!)]
  }
}

export function inspectProviders(input: unknown, selected: unknown, whole: boolean, signal?: AbortSignal) {
  const sources = new Sources(input, signal)
  const facts = selected === undefined ? { whole } : { whole, defaultProvider: identityValue(selected) }
  const result = identitySweep<{ generation: number[]; embedding: number[] }>(
    'providerPreflight', facts, signal, (kind, payload) => sources.read(kind, payload, whole))
  const generation = providerPlan(...sources.select(result.generation), selected as string | undefined)
  return { generation, embedding: sources.select(result.embedding) }
}

export function providerMethods(plan: ProviderIdentityPlan, signal?: AbortSignal) {
  return methods.methods(plan, signal, sources => {
    const rows = plan.providers.map((provider, index) => {
      checkPreflightAbort(signal)
      const setup: CapturedProvider['setup'] = capturedMethod(sources[index]!, 'setup')
      return Object.freeze({ ...provider, setup })
    })
    checkPreflightAbort(signal)
    return rows
  })
}
