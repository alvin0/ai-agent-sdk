/** Collect shallow provider metadata before committing a catalog refresh. */
import {
  MAX_SKILL_CANDIDATES, skillSummary, validateCandidate, SkillCandidateValidationError,
  type SkillCandidateRejectionReason,
  type SkillLookupOptions,
  type SkillProvider, type SkillProviderListOptions } from './definition.ts'
import { emitSkillCandidateDiagnostic, type SkillDiagnosticObserver } from './catalog-diagnostics.ts'
import { captureSkillCatalogSnapshot } from './provider/snapshot.ts'
import type { CapturedSkillProviderPlugin, RuntimeSkillLookupOptions,
  RuntimeSkillSource } from './provider/types.ts'
import { catalogEntryBytes, addUnique, isRuntimeProvider, raceAbort,
  summaryOfCandidate, summaryOfRuntimeCandidate, throwIfAborted,
  type CatalogEntry } from './catalog-entries.ts'
import { admissionDecision, catalogAdmission } from './catalog-admission.ts'

interface Collection {
  readonly entries: Map<string, CatalogEntry>
  readonly maxSkills: number
  readonly maxCatalogBytes: number
  readonly strictCandidates: boolean
  readonly onDiagnostic: SkillDiagnosticObserver | undefined
  readonly isAllowed: (id: string) => boolean
  readonly legacyOptions: SkillProviderListOptions
  readonly runtimeOptions: RuntimeSkillLookupOptions & { readonly allowedSkillIds?: readonly string[] }
}

type CandidateSource = { readonly providerId: string; readonly raw: unknown }

class CatalogCollector {
  private readonly admission: ReturnType<typeof catalogAdmission>
  private readonly ids = new Map<string, number>()

  constructor(readonly config: Collection) {
    this.admission = catalogAdmission(config.maxSkills, config.maxCatalogBytes, Boolean(config.strictCandidates))
  }

  dispose(): void { this.admission.free?.() }

  add(
    id: string,
    value: unknown,
    entry: CatalogEntry,
    candidate?: CandidateSource,
  ): void {
    const allowed = this.config.isAllowed(id)
    const token = this.ids.get(id) ?? this.ids.size
    const provider = candidate !== undefined
    const preflight = this.admission.preflight(token, allowed, provider)
    if (preflight === admissionDecision.skip) return
    if (preflight !== admissionDecision.accept) {
      this.decline(preflight, id, entry, candidate)
      return
    }
    const bytes = this.measure(value, candidate)
    if (bytes === undefined) return
    const status = this.admission.commit(token, bytes, provider)
    if (status !== admissionDecision.accept) {
      this.decline(status, id, entry, candidate)
      return
    }
    this.ids.set(id, token)
    this.config.entries.set(id, entry)
  }

  private measure(value: unknown, candidate: CandidateSource | undefined): number | undefined {
    try { return catalogEntryBytes(value) }
    catch (error: unknown) {
      if (candidate === undefined) throw error
      this.reject(candidate.providerId, candidate.raw, 'catalog-byte-limit', () => { throw error })
      return undefined
    }
  }

  private decline(status: number, id: string, entry: CatalogEntry, candidate: CandidateSource | undefined): void {
    const fail = (): void => {
      if (status === admissionDecision.duplicate) return addUnique(this.config.entries, id, entry)
      if (status === admissionDecision.count) {
        throw new RangeError(`skill catalog exceeds ${this.config.maxSkills} entries`)
      }
      throw new RangeError(`skill catalog exceeds ${this.config.maxCatalogBytes} serialized bytes`)
    }
    if (candidate === undefined) return fail()
    this.reject(candidate.providerId, candidate.raw, rejectionReason(status), fail)
  }

  async runtime(source: CapturedSkillProviderPlugin, signal: AbortSignal | undefined): Promise<void> {
    const raw = await raceAbort(source.list(this.config.runtimeOptions), signal)
    throwIfAborted(signal)
    const snapshot = captureSkillCatalogSnapshot(source, raw, {
      maxSkills: this.config.maxSkills,
      maxBytes: this.config.maxCatalogBytes,
      ...(this.config.onDiagnostic === undefined ? {} : { onDiagnostic: this.config.onDiagnostic }),
      strictCandidates: this.admission.strict,
    })
    for (let index = 0; index < snapshot.candidates.length; index++) {
      const candidate = snapshot.candidates[index]!
      if (!this.config.isAllowed(candidate.id)) continue
      this.add(candidate.id, candidate, { summary: summaryOfRuntimeCandidate(candidate),
        runtimeProvider: source, reference: snapshot.references[index]! }, { providerId: source.id, raw: candidate })
    }
  }

  async legacy(source: SkillProvider, signal: AbortSignal | undefined): Promise<void> {
    const candidates = await raceAbort(source.list(this.config.legacyOptions), signal)
    throwIfAborted(signal)
    if (!Array.isArray(candidates)) {
      throw new TypeError(`skill provider '${source.id}' returned an invalid candidate list`)
    }
    if (this.admission.strict && candidates.length > this.config.maxSkills) {
      throw new RangeError(`skill provider '${source.id}' exceeds the ${this.config.maxSkills}-candidate limit`)
    }
    for (let index = 0; index < Math.min(candidates.length, MAX_SKILL_CANDIDATES); index++) {
      const candidate = candidates[index] as unknown
      try { validateCandidate(candidate as Parameters<typeof validateCandidate>[0], source.id) }
      catch (error: unknown) {
        if (this.admission.strict) throw error
        const reason = error instanceof SkillCandidateValidationError ? error.reason : 'candidate-invalid'
        this.reject(source.id, candidate, reason)
        continue
      }
      const valid = candidate as Parameters<typeof validateCandidate>[0]
      if (!this.config.isAllowed(valid.id)) continue
      // `add` enforces `maxSkills` against admitted entries, so invalid or
      // disallowed candidates earlier in the list do not consume the limit.
      this.add(valid.id, valid, {
        summary: summaryOfCandidate(valid), provider: source, candidate: valid,
      }, { providerId: source.id, raw: candidate })
    }
    if (candidates.length > MAX_SKILL_CANDIDATES) {
      this.reject(source.id, candidates[MAX_SKILL_CANDIDATES], 'candidate-limit')
    }
  }

  private reject(
    providerId: string, candidate: unknown, reason: SkillCandidateRejectionReason,
    strictFailure?: () => void,
  ): void {
    emitSkillCandidateDiagnostic(this.config.onDiagnostic, providerId, candidate, reason)
    if (this.admission.strict) {
      strictFailure?.()
      throw new TypeError(`skill provider '${providerId}' candidate was rejected: ${reason}`)
    }
  }
}

function rejectionReason(status: number): SkillCandidateRejectionReason {
  if (status === admissionDecision.duplicate) return 'duplicate-id'
  return status === admissionDecision.count ? 'candidate-limit' : 'catalog-byte-limit'
}

export async function collectCatalogEntries(
  sources: readonly RuntimeSkillSource[], config: Collection, signal: SkillLookupOptions['signal'],
): Promise<void> {
  const collector = new CatalogCollector(config)
  try {
    for (const source of sources) {
      if (source.kind === 'skill') {
        if (!config.isAllowed(source.id)) continue
        collector.add(source.id, source, { summary: skillSummary(source), direct: source })
      } else if (isRuntimeProvider(source)) {
        await collector.runtime(source, signal)
      } else {
        await collector.legacy(source, signal)
      }
    }
  } finally {
    collector.dispose()
  }
}
