export interface DiagnosticRingBudget {
  record(bytes: number): number
  counters(): Float64Array
}

export interface DeliveryCheckpointBindings {
  readonly DiagnosticRingBudget?: new (maxEvents: number, maxBytes: number) => DiagnosticRingBudget
  deliveryCheckpointFacts?(rows: Uint8Array, sealed: boolean): number
  deliveryAckIds?(allowed: Uint16Array, proposed: Uint16Array): boolean
  deliveryAckIdsText?(allowed: string, proposed: string): boolean
}
