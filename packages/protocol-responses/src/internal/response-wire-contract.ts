export interface ResponsesStreamState {
  open(kind: number): number
  reasoningDelta(index: number, flags: number): boolean
  reasoningDone(index: number, flags: number): number
  finishText(nonempty: boolean): void
  complete(): number
  recoverText(): number
  free?(): void
}

export interface ResponsesWireRuntime {
  readonly ResponsesStream: new (jsonOutput: boolean) => ResponsesStreamState
  responsesRequestPlan(kinds: Uint8Array): Uint8Array
  responsesReplayContent(flags: number): number
  responsesReplaySummary(flags: number): number
  responsesUncachedInput(input: number, cacheRead: number, cacheWrite: number): number
  responsesOutputFormat(text: boolean, supported: boolean): number
}
