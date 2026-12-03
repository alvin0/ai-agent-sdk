import { getPersistentRustRuntime, type SessionInputAdmission } from '../../../internal/rust-runtime/index.ts'

export const sessionInputEvents = { chatStarted: 0, toolCalled: 1, stepEnded: 2, terminal: 3 } as const
export const pendingInputKinds = { none: 0, ordinary: 1, extending: 2 } as const

export function createInputAdmission(): SessionInputAdmission {
  const Binding = getPersistentRustRuntime()?.SessionInputAdmission
  return Binding === undefined ? new CompatibleInputAdmission() : new Binding()
}

class CompatibleInputAdmission implements SessionInputAdmission {
  private roundInFlight = false
  private calledTools = false
  private pendingInput: number = pendingInputKinds.none

  inFlight(): boolean { return this.roundInFlight }
  pending(): number { return this.pendingInput }
  setRound(inFlight: boolean): void { this.roundInFlight = inFlight }

  observe(event: number): boolean {
    if (event === sessionInputEvents.chatStarted) {
      this.roundInFlight = true
      this.calledTools = false
      return false
    }
    if (!this.roundInFlight) return false
    if (event === sessionInputEvents.toolCalled) {
      this.calledTools = true
      return false
    }
    if (event === sessionInputEvents.terminal || (event === sessionInputEvents.stepEnded && this.calledTools)) {
      this.roundInFlight = false
      return true
    }
    return false
  }

  recordQueued(extending: boolean): void {
    if (extending) this.pendingInput = pendingInputKinds.extending
    else if (this.pendingInput === pendingInputKinds.none) this.pendingInput = pendingInputKinds.ordinary
  }

  clearQueued(): void { this.pendingInput = pendingInputKinds.none }

  claimExtending(): boolean {
    if (this.pendingInput !== pendingInputKinds.extending) return false
    this.roundInFlight = false
    return true
  }
}
