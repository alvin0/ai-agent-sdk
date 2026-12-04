export interface EmbeddingProfileBindings {
  embeddingSpaceId?(words: Uint16Array): Uint16Array | null | undefined
  embeddingSpaceIdText?(words: string): string | null | undefined
  embeddingSpacesEqual?(left: Uint16Array, right: Uint16Array): boolean | null | undefined
  embeddingSpacesEqualText?(left: string, right: string): boolean | null | undefined
}
