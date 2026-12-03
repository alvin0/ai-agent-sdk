import { getRustRuntime } from '../internal/rust-runtime/index.ts'
import { utf16Units } from './utf16.ts'

type Index = InstanceType<NonNullable<ReturnType<typeof getRustRuntime>>['AssistantToolIdIndex']>
const FIRST_OCCURRENCE = 1

/** One synchronous occurrence scan. JS still owns keys whose runtime values
 * are not strings, which can arise from mutable provider getters. */
export class Occurrences {
  private readonly Index = getRustRuntime()?.AssistantToolIdIndex
  private opaque: Set<unknown> | undefined
  private index: Index | undefined

  has(value: unknown): boolean {
    if (typeof value !== 'string' || this.Index === undefined) return this.opaque?.has(value) === true
    const index = this.index
    return index !== undefined
      && (index.hasTextAt?.(value, FIRST_OCCURRENCE) ?? index.hasAt(utf16Units(value), FIRST_OCCURRENCE))
  }

  add(value: unknown): void {
    if (typeof value !== 'string' || this.Index === undefined) {
      (this.opaque ??= new Set()).add(value)
      return
    }
    const index = this.index ??= new this.Index()
    if (index.recordText === undefined) index.record(utf16Units(value), FIRST_OCCURRENCE)
    else index.recordText(value, FIRST_OCCURRENCE)
  }

  release(): void { this.index?.free?.() }
}
