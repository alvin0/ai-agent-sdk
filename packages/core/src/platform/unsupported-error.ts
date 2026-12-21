import type { UniversalFeature } from './config.ts'

export class UnsupportedRuntimeError extends Error {
  readonly code = 'UNSUPPORTED_RUNTIME' as const
  constructor(readonly feature: UniversalFeature) {
    super(`Required Web Platform feature is unavailable: ${feature}`)
    this.name = 'UnsupportedRuntimeError'
  }
}
