import { compositionPolicy, requireCompositionRuntime, scalar } from '../../internal/rust-host/composition.ts'
import { arrayData, objectValue, ownData } from '../common/data.ts'
import type { ObservationDeliveryAck, ObservationDeliveryBatch } from '../exporter/delivery-types.ts'
export class DeliveryAckError extends Error { declare readonly code: string }

const hooks = () => ({ objectValue, compositionPolicy, ownData, arrayData, scalar, DeliveryAckError })
export function validateDeliveryAck(value: unknown, batch: ObservationDeliveryBatch): ObservationDeliveryAck {
  return requireCompositionRuntime().coreJsGlue('compositionHelpers',
    ['deliveryAck', [value, batch], hooks()]) as ObservationDeliveryAck
}