import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { PostToolDecision, PreToolDecision } from './pipeline.ts'

const preToolPolicyCodes = { allow: 0, deny: 1, ask: 2 }
const postToolPolicyCodes = { accept: 0, replace: 1, block: 2 }

export const approvalPolicyCodes = { allow: 0, deny: 1, abort: 2, invalid: 3 }

export function matchesPreToolDecision<Kind extends 'deny' | 'ask'>(
  verdict: PreToolDecision, expected: Kind,
): verdict is Extract<PreToolDecision, { kind: Kind }> {
  const kind = verdict.kind
  const runtime = getRustRuntime()
  return runtime === undefined ? kind === expected
    : runtime.preToolPolicy(policyLabel(kind)) === preToolPolicyCodes[expected]
}

export function matchesPostToolDecision<Kind extends 'accept' | 'replace'>(
  verdict: PostToolDecision, expected: Kind,
): verdict is Extract<PostToolDecision, { kind: Kind }> {
  const kind = verdict.kind
  const runtime = getRustRuntime()
  return runtime === undefined ? kind === expected
    : runtime.postToolPolicy(policyLabel(kind)) === postToolPolicyCodes[expected]
}

export function classifyApproval(answer: unknown): number {
  const runtime = getRustRuntime()
  if (runtime !== undefined) return runtime.approvalPolicy(policyLabel(answer))
  switch (answer) {
  case 'allow': return approvalPolicyCodes.allow
  case 'deny': return approvalPolicyCodes.deny
  case 'abort': return approvalPolicyCodes.abort
  default: return approvalPolicyCodes.invalid
  }
}

function policyLabel(value: unknown): string {
  return typeof value === 'string' ? value : ''
}
