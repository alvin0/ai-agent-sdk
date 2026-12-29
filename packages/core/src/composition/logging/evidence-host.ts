import type { JsonObject } from '../../primitives/index.ts'
import type { ObservationEvent } from '../../observation/index.ts'
import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import { objectValue } from '../common/data.ts'

function scalar(descriptor?: PropertyDescriptor): unknown {
  if (descriptor === undefined) return undefined
  if (!('value' in descriptor)) return false
  const value: unknown = descriptor.value
  if (value === undefined || typeof value === 'string') return value
  if (typeof value === 'number' && Number.isFinite(value)) return value
  return false
}

/** Pass only own scalar evidence fields. Ordinary messages need no schema check. */
export function validateIntegrationEvidence(fields: Readonly<JsonObject>): boolean {
  const marker = Object.getOwnPropertyDescriptor(fields, 'integrationSchemaVersion')
  if (marker === undefined) return false
  try {
    const source = objectValue(fields)
    const read = (key: string) => scalar(Object.getOwnPropertyDescriptor(source, key))
    return compositionPolicy('integrationEvidence', {
      integrationSchemaVersion: scalar(marker) ?? false,
      integrationFamily: read('integrationFamily'), integrationOperation: read('integrationOperation'),
      operationId: read('operationId'), kind: read('kind'),
      attemptId: read('attemptId'), attemptNumber: read('attemptNumber'),
      status: read('status'), durationMs: read('durationMs'), errorCode: read('errorCode'),
    })
  } catch { throw new TypeError('Invalid integration evidence') }
}

export function eventHasIntegrationEvidence(event: ObservationEvent): boolean {
  try {
    if (event.name !== 'sdk.log') return false
    const fields = Object.getOwnPropertyDescriptor(event.data, 'fields')
    return fields !== undefined && 'value' in fields
      && validateIntegrationEvidence(fields.value as Readonly<JsonObject>)
  } catch { return false }
}
