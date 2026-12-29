import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import { arrayData, capturedMethod, capturedOptionalMethod, objectValue, ownData } from '../common/data.ts'
import { checkPreflightAbort, invalidPreflight } from '../common/errors.ts'
import { identitySweep, identityValue, MethodCapture } from '../common/identity.ts'
import { OBSERVATION_EXPORTER_API_VERSION, type ExporterMetadata, type ExporterRegistrationMetadata,
  type ObservationExporterPlugin, type RuntimeObservationExporterRegistration } from './types.ts'
import type { ExporterIdentityPlan } from './preflight.ts'

const methods = new MethodCapture<ExporterIdentityPlan, RuntimeObservationExporterRegistration>()

function read(source: object, key: string) {
  const value = ownData(source, key, key !== 'kind' && key !== 'apiVersion')
  if (key === 'supportedBoundaries') return arrayData(value, 3).map(identityValue)
  return identityValue(value)
}

function freeze(metadata: ExporterMetadata) {
  Object.freeze(metadata.supportedBoundaries)
  return Object.freeze(metadata)
}

export function metadataFor(source: object) {
  return freeze(compositionPolicy<ExporterMetadata>('exporterMetadata', 0, (_, value) => {
    const [, field] = value as [number, string]
    return read(source, field)
  }))
}

function capture(sources: readonly object[], metadata: ExporterMetadata[], signal?: AbortSignal) {
  const callbacks = sources.map(() => ({}))
  compositionPolicy('exporterMethods', sources.length, (kind, value) => {
    if (kind === 'checkAbort') return checkPreflightAbort(signal)
    const [index, key, required] = value as [number, string, boolean]
    const method = (required ? capturedMethod : capturedOptionalMethod)(sources[index]!, key)
    if (method !== undefined) Reflect.set(callbacks[index]!, key, method)
  })
  return metadata.map((row, index) => Object.freeze({
    kind: 'observation-exporter', apiVersion: OBSERVATION_EXPORTER_API_VERSION, ...row, ...callbacks[index],
  }) as ObservationExporterPlugin)
}

export function exporterView(source: object, metadata: ExporterMetadata, signal?: AbortSignal) {
  return capture([source], [metadata], signal)[0]!
}

export function captureDefinition(input: unknown) {
  try {
    const source = objectValue(input)
    return exporterView(source, metadataFor(source))
  } catch { throw invalidPreflight() }
}

export function identities(input: unknown, signal?: AbortSignal) {
  let rows: readonly unknown[]
  const sources: object[] = []
  const registrations = identitySweep<ExporterRegistrationMetadata[]>('exporterIdentities', null, signal,
    (kind, value) => {
      try {
        switch (kind) {
          case 'checkAbort': return checkPreflightAbort(signal)
          case 'registrations':
            rows = arrayData(input, value as number)
            return rows.length
          case 'source':
            sources[value as number] = objectValue(ownData(objectValue(rows[value as number]), 'exporter'))
            return null
          default: {
            const [index, key] = value as [number, string]
            if (kind === 'exporterField') return read(sources[index]!, key)
            return identityValue(ownData(objectValue(rows[index]), key))
          }
        }
      } catch {
        checkPreflightAbort(signal)
        throw invalidPreflight()
      }
    })
  for (const row of registrations) {
    freeze(row.exporter)
    Object.freeze(row)
  }
  return methods.remember(Object.freeze({ registrations: Object.freeze(registrations) }), sources)
}

export function exporterMethods(plan: ExporterIdentityPlan, signal?: AbortSignal) {
  return methods.methods(plan, signal, sources => {
    const metadata = plan.registrations.map(row => row.exporter)
    const exporters = capture(sources, metadata, signal)
    return plan.registrations.map((row, index) => Object.freeze({ ...row, exporter: exporters[index]! }))
  })
}
