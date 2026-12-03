export interface EmbeddingUsageRollup {
  offer(rows: Float64Array): Uint8Array
  addIndexes(indexes: Float64Array): void
  finish(batches: number): Float64Array
  free?(): void
}

export interface EmbeddingUsageBindings {
  readonly EmbeddingUsageRollup: new (inputCount: number) => EmbeddingUsageRollup
  embeddingUsageRollupOnce(inputCount: number, batchRows: number, words: Float64Array): Float64Array
  normalizeEmbeddingUsage(input: number | undefined, total: number | undefined): Float64Array
}
