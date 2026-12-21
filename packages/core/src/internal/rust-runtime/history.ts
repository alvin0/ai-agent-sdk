// @generated from rust/core/src/public_types by scripts/generate-public-types.mjs

export interface HistoryJournal {
  commit(replacements: Uint8Array, storedBytes: number): void;
  length(): number;
  payloadSlots(): Uint32Array;
  generation(): number;
  storedBytes(): number;
  subtractBytes(delta: number): void;
  resetImages(): void;
  addImages(first: number, counts: Uint32Array, persist: boolean): void;
  storedImagePlan(count: number): Uint32Array;
  removeImages(count: number): void;
  retainMetrics(persisted: boolean, count: number, bytes: number): void;
  imageMetrics(): Float64Array;
}

export interface HistoryIndex {
  fork(): HistoryIndex;
  compactionStep?(handle: number, operation: number, flags: number): number;
  compactionGuard(id: Uint16Array, action: number): number;
  recordCompaction(id: Uint16Array, action: number): void;
  compactionOutcome(id: Uint16Array, flags: number): number;
  firstInvisible(targets: Uint32Array, skipZero: boolean): number;
  hasVisibleInRange(from: number, to: number): boolean;
  removeRange(from: number, to: number): void;
  removeTargets(targets: Uint32Array): void;
  recordMessage(seq: number): void;
  recordMessages?(seqs: Uint32Array): void;
  recordMessageTriple?(first: number, second: number, third: number): void;
  recordUserInputRange?(start: number, sources: string, cutoff: number): boolean;
  taskChangedSince?(seq: number): boolean;
  recordTerminalInputRange?(start: number, sources: string, completePrefix: boolean): number;
  terminalInputState?(completePrefix: boolean): number;
  free?(): void;
}

export interface HistoryBindings {
  readonly HistoryJournal: new () => HistoryJournal;
  historyCheckBytes(sizes: Float64Array, total: number, maxEntryBytes: number, maxBytes: number): Float64Array;
  readonly HistoryIndex: new () => HistoryIndex;
  validateHistoryMetadata(phase: number, facts: Float64Array): number;
  validateHistoryToolFields?(phase: number, flags: number, value: number): number;
  validateHistoryPruneFields?(original: number, seq: number, before: number, after: number): number;
  validateHistoryEndFields?(threshold: number, nonCompactable: number, backoff: number, cooldown: number): number;
  projectHistoryReplay?(words: Float64Array): Uint32Array;
  projectHistoryReplayText?(words: string): string;
  projectHistoryIndexes(entryCount: number, codes: Uint32Array): Uint32Array;
  projectHistoryIndexesText?(entryCount: number, codes: string): Uint32Array;
  planHistoryToolPairing(words: Uint32Array): Uint32Array;
  planHistoryToolPairingText?(words: string): Uint32Array;
}
