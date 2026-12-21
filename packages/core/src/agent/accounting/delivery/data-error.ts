import { DELIVERY_ERROR_CODES } from './config.ts'

export class DeliveryDataError extends Error {
  readonly code = DELIVERY_ERROR_CODES.DATA_INVALID
  constructor() { super('Observation delivery data is invalid'); this.name = 'DeliveryDataError' }
}