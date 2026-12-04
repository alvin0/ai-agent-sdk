export interface ObservationRedactionScanner {
  scan(units: Uint16Array, finalWindow: boolean): Float64Array
  scanText?(value: string, finalWindow: boolean): Float64Array
  free?(): void
}

export interface TextPolicyBindings {
  readonly ObservationRedactionScanner?: new (named: boolean) => ObservationRedactionScanner
  agentMarkerCheck?(units: Uint16Array, test: number): boolean
  agentMarkerCheckText?(text: string, test: number): boolean
  agentMarkerProject?(units: Uint16Array, mode: number): Uint16Array
  agentMarkerProjectText?(text: string, mode: number): Uint16Array
  jsonWriteLocation?(units: Uint16Array, hasBom: boolean, reportedOffset: number): Float64Array
  jsonWriteLocationText?(value: string, hasBom: boolean, reportedOffset: number): Float64Array
  redactObservationTextString?(value: string): string | null | undefined
  redactObservationText?(value: Uint16Array): Uint16Array
}
