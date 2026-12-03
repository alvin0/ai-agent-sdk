import { getRustRuntime, type EvidenceSelection } from '../../internal/rust-runtime/index.ts'

export const EvidenceFlag = { Diagnostic: 1, FirstFailure: 2 } as const

export function createEvidenceSelection(lineCount: number): EvidenceSelection {
  const RustSelection = getRustRuntime()?.EvidenceSelection
  return RustSelection === undefined ? new CompatibilitySelection(lineCount) : new RustSelection(lineCount)
}

export function projectDiagnosticLines(classification: Uint8Array): readonly number[] | Uint32Array {
  const runtime = getRustRuntime()
  return runtime === undefined
    ? compatibilityDiagnosticLines(classification)
    : runtime.evidenceDiagnosticLines(classification)
}

function compatibilityDiagnosticLines(classification: Uint8Array): number[] {
  const result: number[] = []
  let covered = 0
  for (let index = 0; index < classification.length; index++) {
    const facts = classification[index] ?? 0
    const diagnostic = (facts & EvidenceFlag.Diagnostic) !== 0
    const failure = (facts & EvidenceFlag.FirstFailure) !== 0
    if (!diagnostic && !failure) continue
    const start = diagnostic ? Math.max(0, index - 1) : index
    const end = failure ? classification.length : Math.min(classification.length, index + 3)
    for (let position = Math.max(start, covered); position < end; position++) result.push(position + 1)
    covered = Math.max(covered, end)
    if (failure) break
  }
  return result
}

class CompatibilitySelection implements EvidenceSelection {
  private readonly lines = new Set<number>()
  private previous = 0

  constructor(private readonly lineCount: number) {}

  acceptLine(line: number): boolean {
    if (!Number.isSafeInteger(line) || line <= this.previous || line > this.lineCount) return false
    this.lines.add(line)
    this.previous = line
    return true
  }

  covers(required: Uint32Array): boolean {
    return required.length > 0 && required.every(line => this.lines.has(line))
  }

  selected(): Uint32Array { return Uint32Array.from(this.lines) }
}
