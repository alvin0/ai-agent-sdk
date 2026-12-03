/**
 * The one owner of a step's tool-call budget.
 *
 * Every dispatch in a step — a model-issued call or a call a program makes on
 * the model's behalf — reserves here before authorization and confirms only
 * when its body actually starts. A second counter anywhere else is how a nested
 * caller ends up running ten bodies against a budget of three.
 */
export interface ToolAdmission {
  /**
   * Reserve room for one call about to be authorized.
   * @param exempt - Whether the tool is `budgetExempt`; exempt calls never spend budget.
   * @returns A ticket, or `undefined` when the budget declines the call.
   */
  reserve(exempt: boolean): AdmissionTicket | undefined
  /** Dispatched calls that spent budget; exempt tools are excluded. */
  readonly budgeted: number
  /** Keep the step alive while a nested call may still reach a reservation. */
  retain(): () => void
  /** Release the scheduling owner's reference after the step finishes. */
  close(): void
}

/** One reservation. Exactly one of `confirm` or `release` takes effect. */
export interface AdmissionTicket {
  /** Whether confirming this ticket spends budget. */
  readonly budgeted: boolean
  /** The body is starting: the reservation becomes spent budget. */
  confirm(): void
  /** The call will not run: return the reservation. */
  release(): void
}

/**
 * @param limit - Budgeted dispatches this step may still make, or `unbounded`
 *   when the budget is a notice rather than a wall.
 * @returns A fresh admission for one step.
 */
export function createToolAdmission(limit: number | 'unbounded'): ToolAdmission {
  const ceiling = limit === 'unbounded' ? Number.POSITIVE_INFINITY : Math.max(0, limit)
  const RuntimeAdmission = getRustRuntime()?.ToolAdmission ?? CompatibilityAdmission
  const admission = new RuntimeAdmission(ceiling)
  let references = 1
  const release = (): void => {
    references--
    if (references === 0 && 'free' in admission) admission.free?.()
  }
  return {
    reserve(exempt) {
      if (!admission.reserve(exempt)) return undefined
      return reservation(confirmed => admission.settle(exempt, confirmed), exempt)
    },
    get budgeted() { return admission.budgeted },
    retain() { references++; return release },
    close: release,
  }
}
import { getRustRuntime } from '../../internal/rust-runtime/index.ts'


function reservation(settle: (confirmed: boolean) => void, exempt: boolean): AdmissionTicket {
  let settled = false
  const finish = (confirmed: boolean): void => {
    if (settled) return
    settled = true
    settle(confirmed)
  }
  return { budgeted: !exempt, confirm: () => finish(true), release: () => finish(false) }
}

/** Compatibility for a host where neither compiled backend can be loaded. */
class CompatibilityAdmission {
  private reserved = 0
  private spent = 0

  constructor(private readonly ceiling: number) {}

  reserve(exempt: boolean): boolean {
    if (exempt) return true
    if (this.spent + this.reserved >= this.ceiling) return false
    this.reserved++
    return true
  }

  settle(exempt: boolean, confirmed: boolean): void {
    if (exempt) return
    this.reserved--
    if (confirmed) this.spent++
  }

  get budgeted(): number { return this.spent }
}
