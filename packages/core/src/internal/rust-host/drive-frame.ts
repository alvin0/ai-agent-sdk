// Only the reactions keep the frame reachable across an await. The engine
// observes intrinsic promises, so each subscription invokes just one branch.
const DrivePromise = Promise
interface DriveHandles { owner: unknown; state: unknown; effects: unknown }

export function driveFrame(this: object, handles: DriveHandles, success: { pending: unknown }, signal: unknown,
  resume: (frame: object, rejected: boolean, value: unknown) => void) {
  const { owner, state, effects } = handles
  let resolve!: (value: unknown) => void
  let reject!: (reason: unknown) => void
  const promise = new DrivePromise<unknown>((ok, fail) => { resolve = ok; reject = fail })
  const frame = {
    __proto__: null, host: this, owner, state, effects, success, signal, promise, resolve, reject,
    cleanup: success.pending,
    fulfilled(value: unknown): void { resume(frame, false, value) },
    rejected(reason: unknown): void { resume(frame, true, reason) },
  }
  return frame
}
