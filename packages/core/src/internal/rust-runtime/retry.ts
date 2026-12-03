import { getRustRuntime } from './index.ts'

export const RetryFacts = {
  Aborted: 1,
  Always: 2,
  AllowedCode: 4,
} as const

export const RetryAdmission = {
  Aborted: 0,
  GiveUp: 1,
  Retry: 2,
} as const

export function admitRetry(flags: number, retries: number, limit: number): number {
  const runtime = getRustRuntime()
  if (runtime !== undefined && typeof retries === 'number' && typeof limit === 'number') {
    return runtime.retryAdmission(flags, retries, limit)
  }
  if ((flags & RetryFacts.Aborted) !== 0) return RetryAdmission.Aborted
  const allowed = (flags & RetryFacts.Always) !== 0 || ((flags & RetryFacts.AllowedCode) !== 0 && retries < limit)
  return allowed ? RetryAdmission.Retry : RetryAdmission.GiveUp
}
