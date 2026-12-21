/** Queue completions from host callbacks that can suspend on a Rust decision. */
export class RunReadyMailbox<T> {
  private queue: T[] = []
  private receive?: (value: T[]) => void
  private closed = false
  private notifying = false

  post(value: T): void {
    if (this.closed) return
    this.queue.push(value)
    if (this.receive !== undefined && !this.notifying) {
      this.notifying = true
      queueMicrotask(this.deliver)
    }
  }

  take(): T[] | Promise<T[]> {
    if (this.closed || this.queue.length > 0) return this.drain()
    if (this.receive !== undefined) throw new Error("A run has multiple pending completion readers")
    return new Promise(resolve => { this.receive = resolve })
  }

  close(): void {
    this.closed = true
    this.queue = []
    this.deliver()
  }

  private readonly deliver = () => {
    this.notifying = false
    const receive = this.receive
    if (receive === undefined) return
    delete this.receive
    receive(this.drain())
  }

  private drain(): T[] {
    const batch = this.queue
    this.queue = []
    return batch
  }
}
