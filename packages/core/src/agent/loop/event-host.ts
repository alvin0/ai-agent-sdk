import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'

type Taker<T> = { resolve(item: IteratorResult<T>): void; reject(error: unknown): void }
const end = { done: true, value: undefined } as const

export class AwaitedEventQueue<T> {
  private readonly state = new (requireRustRuntime().LoopEventQueue)()
  private slot: { value: T; consumed(): void } | undefined
  private taker: Taker<T> | undefined
  private space: (() => void) | undefined
  private failure: unknown

  push(value: T): Promise<void> { return this.publish(value, this.state.step(0)) }
  private publish(value: T, action: number): Promise<void> {
    switch (action) {
      case 1: return new Promise(consumed => { this.slot = { value, consumed } })
      case 2: this.taker!.resolve({ done: false, value }); this.taker = undefined; return Promise.resolve()
      case 3: return new Promise<void>(resolve => { this.space = resolve })
        .then(() => this.publish(value, this.state.step(4)))
      default: return Promise.resolve()
    }
  }
  take(): Promise<IteratorResult<T>> {
    switch (this.state.step(1)) {
      case 4: {
        const { value, consumed } = this.slot!
        consumed(); this.slot = undefined; this.space?.(); this.space = undefined
        return Promise.resolve({ done: false, value })
      }
      case 5: return Promise.reject(this.failure)
      case 6: return new Promise((resolve, reject) => { this.taker = { resolve, reject } })
      default: return Promise.resolve(end)
    }
  }
  close(): void { this.finish(this.state.step(2), taker => taker.resolve(end)) }
  fail(error: unknown): void { this.failure = error; this.finish(this.state.step(3), taker => taker.reject(error)) }
  private finish(actions: number, settle: (taker: Taker<T>) => void): void {
    if (actions & 1) this.slot!.consumed()
    if (actions & 2) this.space!()
    if (actions & 4) settle(this.taker!)
    this.slot = undefined; this.space = undefined; this.taker = undefined
  }
}
