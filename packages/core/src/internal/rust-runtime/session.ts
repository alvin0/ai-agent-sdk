export interface SessionInputAdmission {
  inFlight(): boolean
  pending(): number
  setRound(inFlight: boolean): void
  observe(event: number): boolean
  recordQueued(extending: boolean): void
  clearQueued(): void
  claimExtending(): boolean
  free?(): void
}

export interface SessionBindings {
  hasOutstandingSessionInput(count: number, read: (address: number) => boolean): boolean
  readonly SessionInputAdmission: new () => SessionInputAdmission
  validateSessionLimitFacts?(facts: Float64Array, overflow: string, exhausted: string): number
}
