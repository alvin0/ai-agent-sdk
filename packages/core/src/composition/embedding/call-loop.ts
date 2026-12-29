import { exception, runBatch } from './call-batch.ts'
import { type Call, Channel, type Effect, type Send } from './call-packet.ts'
import { Results } from './call-results.ts'

/** Each admitted ticket has its own await chain. Only the Rust poll grants another ticket. */
class Driver {
  private readonly results: Results
  private readonly pending = new Set<Promise<void>>()
  private wake: (() => void) | undefined
  private first: { error: unknown } | undefined

  constructor(private readonly port: Channel) {
    this.results = new Results(port)
  }

  private send(ticket: Send) {
    const done = runBatch(this.port, ticket, this.results).catch((error: unknown) => {
      this.first ??= { error }
    }).then(() => {
      this.pending.delete(done)
      this.wake?.()
      this.wake = undefined
    })
    this.pending.add(done)
  }

  private poll() {
    const { call, flow } = this.port
    return this.port.receive(flow.poll(call.signal.aborted))
  }

  private measure(effect: Effect) {
    try {
      while ('measure' in effect) effect = this.port.measure(effect.measure)
      return effect
    } catch (error) {
      this.first ??= { error }
      return this.port.receive(this.port.flow.fault())
    }
  }

  private async pull(effect: Effect) {
    if ('pending' in effect) {
      if (this.pending.size) await new Promise<void>(resolve => { this.wake = resolve })
      return Promise.resolve().then(() => this.poll())
    }
    if ('read' in effect) return this.results.read(effect.read)
    if ('collect' in effect) {
      if (this.pending.size) await Promise.all(this.pending)
      if (this.first) throw this.first.error
      return this.results.collect()
    }
    if (!('send' in effect)) throw new Error('Unexpected embedding effect')
    await Promise.resolve() // Match the asynchronous iterator pull before invoking the provider.
    if (this.port.call.signal.aborted) return this.port.receive(this.port.flow.skip(effect.send.id))
    this.send(effect.send)
    if (!effect.send.more) return { pending: true } as const
    return Promise.resolve().then(() => this.measure(this.poll()))
  }

  async run() {
    try {
      let effect = this.port.start()
      for (;;) {
        effect = this.measure(effect)
        if ('finish' in effect) return this.results.finish(effect.finish)
        if ('fault' in effect) {
          await Promise.all(this.pending)
          if (this.first) throw this.first.error
          throw exception(this.port.call, effect.fault)
        }
        effect = await this.pull(effect)
      }
    } finally {
      this.port.flow.free?.()
    }
  }
}

export function runPrepared(call: Call) {
  return new Driver(new Channel(call)).run()
}
