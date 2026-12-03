import { getPersistentMcpRuntime, type McpPolicy } from '../internal/rust-runtime/index.ts'
import type { ResolvedMcpReconnectOptions } from './api-types.ts'

export const RECONNECT_IGNORED = -1
export const RECONNECT_DISABLED = -2
export const RECONNECT_EXHAUSTED = -3

export function createMcpPolicy(options: ResolvedMcpReconnectOptions): McpPolicy {
  const Rust = getPersistentMcpRuntime()?.McpPolicy
  return Rust === undefined
    ? new CompatibilityMcpPolicy(options)
    : new Rust(Boolean(options.enabled), options.initialDelayMs, options.maxDelayMs, options.maxAttempts)
}

class CompatibilityMcpPolicy implements McpPolicy {
  private generation = 0
  private active = false
  private closed = false
  private attempts = 0
  private connectedAt: number | undefined

  constructor(private readonly options: ResolvedMcpReconnectOptions) {}

  setGeneration(active: boolean): number {
    this.active = active
    return active ? ++this.generation : 0
  }

  acceptsGeneration(token: number): boolean {
    return !this.closed && this.active && this.generation === token
  }

  close(): void { this.closed = true }

  markConnected(at: number): void { this.connectedAt = at }

  get reconnectAttempts(): number { return this.attempts }

  reconnectNeedsTime(timerPending: boolean): boolean {
    return !this.closed && !timerPending && this.options.enabled && this.connectedAt !== undefined
  }

  planReconnect(timerPending: boolean, now: number): number {
    if (this.closed || timerPending) return RECONNECT_IGNORED
    if (!this.options.enabled) return RECONNECT_DISABLED
    if (this.connectedAt !== undefined && now - this.connectedAt >= this.options.maxDelayMs) this.attempts = 0
    this.connectedAt = undefined
    this.attempts += 1
    if (this.attempts > this.options.maxAttempts) return RECONNECT_EXHAUSTED
    return Math.min(this.options.maxDelayMs, this.options.initialDelayMs * 2 ** (this.attempts - 1))
  }
}
