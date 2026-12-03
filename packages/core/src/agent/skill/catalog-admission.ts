import { getRustRuntime, type RustRuntime } from '../../internal/rust-runtime/index.ts'

export const admissionDecision = { accept: 0, skip: 1, duplicate: 2, count: 3, bytes: 4 } as const

export function catalogAdmission(
  maxSkills: number, maxBytes: number, strict: boolean,
): InstanceType<RustRuntime['SkillCatalogAdmission']> {
  const Admission = getRustRuntime()?.SkillCatalogAdmission ?? CompatibilityAdmission
  return new Admission(maxSkills, maxBytes, strict)
}

class CompatibilityAdmission {
  private readonly ids = new Set<number>()
  private bytes = 0

  constructor(
    private readonly maxSkills: number,
    private readonly maxBytes: number,
    readonly strict: boolean,
  ) {}

  preflight(id: number, allowed: boolean, candidate: boolean): number {
    if (!allowed) return admissionDecision.skip
    if (!candidate) return admissionDecision.accept
    if (this.ids.has(id)) return admissionDecision.duplicate
    return this.capacity()
  }

  commit(id: number, bytes: number, candidate: boolean): number {
    if (candidate) {
      const preflight = this.preflight(id, true, true)
      if (preflight !== admissionDecision.accept) return preflight
    }
    const total = this.bytes + bytes
    if (total > this.maxBytes) return admissionDecision.bytes
    this.bytes = total
    const capacity = this.capacity()
    if (capacity !== admissionDecision.accept) return capacity
    if (this.ids.has(id)) return admissionDecision.duplicate
    this.ids.add(id)
    return admissionDecision.accept
  }

  private capacity(): number {
    return this.ids.size >= this.maxSkills ? admissionDecision.count : admissionDecision.accept
  }
}
