/**
 * Per-call policy resolution.
 *
 * The policy is carried per capability call rather than fixed on the provider:
 * two consumers may confine under different boundaries at the same instant, and
 * an approved escalation is a new call with a wider policy — never a mutation
 * of shared provider state.
 */

import type { SandboxApproval } from './approval.ts'
import { requireSandboxApproval } from './approval.ts'
import type { FileSystemAccess, FileSystemEntry } from './entries.ts'
import { orderEntries } from './entries.ts'
import { SandboxPolicyError } from './errors.ts'
import { narrowsAuthority } from './internal/rust-runtime/index.ts'
import type { ConfinedSandboxMode, SandboxMode } from './mode.ts'
import type { NetworkMode } from './network.ts'
import { narrowNetwork } from './network.ts'
import { isConfinedMode, isSandboxMode, modeAuthority } from './mode.ts'
import { isAbsolutePath, normalizePath } from './path.ts'

/** The complete file-effect policy resolved for one capability call. */
export interface SandboxExecutionPolicy {
  /** The file-effect mode this execution runs under. */
  readonly mode: SandboxMode
  /** Absolute root directory `workspace-write` may write under. */
  readonly workspaceRoot: string
  /** Nested carve-outs layered over the mode's base grant. */
  readonly entries?: readonly FileSystemEntry[]
  /** Untrusted per-call carve-outs, kept separate so they can only intersect. */
  readonly restrictions?: readonly FileSystemEntry[]
  /** Carve-outs carried by a minted approval and therefore allowed to widen. */
  readonly approvedEntries?: readonly FileSystemEntry[]
  /**
   * The access in force where no layer applies.
   *
   * `read` — the default — means the host is readable and a policy closes
   * paths one at a time, which is a deny-list: it protects what someone
   * remembered to name. `deny` inverts that into an allow-list, where nothing
   * is readable until an entry says so, and a path nobody thought about is
   * closed rather than open.
   */
  readonly baseline?: FileSystemAccess
  /**
   * What this execution may reach over the network. Independent of
   * {@link SandboxExecutionPolicy.mode}, which governs file effects only.
   */
  readonly network?: NetworkMode
  /** Opaque calling-session identity; backends key per-session state off it. */
  readonly sessionId?: string
}

/**
 * A policy narrowed to a confining mode — the only shape a provider accepts.
 * Resolution happens at the consumer boundary; the provider treats what it
 * receives as fully specified and never re-defaults anything.
 */
export interface SandboxPolicy extends SandboxExecutionPolicy {
  readonly mode: ConfinedSandboxMode
}

/**
 * Inputs that select the policy for one capability call.
 *
 * `mode` and `entries` are the UNTRUSTED half: they arrive from whatever asked
 * for the execution, which in an agent is a model-authored tool payload. They
 * may only narrow. Widening lives behind {@link approval}, which a tool payload
 * cannot contain because it is a capability rather than data.
 */
export interface SandboxPolicyRequest {
  /**
   * The mode the caller asks for. Honoured only when it is at least as strict
   * as the session's own mode — a request can tighten its own execution, never
   * loosen it.
   */
  readonly mode?: SandboxMode
  /** The calling session's mode, as last logged for that session. */
  readonly sessionMode?: SandboxMode
  /** The calling session's immutable cwd; becomes the workspace boundary. */
  readonly cwd?: string
  /**
   * Carve-outs the caller asks for. Restrictions only: a `write` entry here is
   * an escalation attempt and is refused, because granting write to `.git` or
   * `~/.ssh` defeats the boundary just as completely as raising the mode.
   */
  readonly entries?: readonly FileSystemEntry[]
  /** The network reach the caller asks for; honoured only when it narrows. */
  readonly network?: NetworkMode
  /** An approval minted by `approveSandboxEscalation`; the only way to widen. */
  readonly approval?: SandboxApproval
  /** Opaque calling-session identity. */
  readonly sessionId?: string
}

/** Deployment-level fallbacks applied when a request omits them. */
export interface SandboxPolicyDefaults {
  /** Mode for calls that carry neither an override nor a session mode. */
  readonly mode: SandboxMode
  /** Workspace root for agentless calls and sessions without a cwd. */
  readonly workspaceRoot: string
  /** Carve-outs that always apply, before request-supplied ones. */
  readonly entries?: readonly FileSystemEntry[]
  /** Access where no layer applies; see {@link SandboxExecutionPolicy.baseline}. */
  readonly baseline?: FileSystemAccess
  /**
   * Network reach for calls that do not narrow it. Defaults to `allow-all`,
   * which is what this package did before the seam existed; a deployment
   * running anything untrusted should set `deny` and widen per call.
   */
  readonly network?: NetworkMode
}

/**
 * Resolve the complete policy for one capability call.
 *
 * Authority only ever decreases across untrusted inputs: the deployment default
 * and the session's mode set a ceiling, a request may narrow beneath it, and a
 * minted approval is the single path that raises it. A session cwd is its
 * `workspace-write` boundary; the configured root is the fallback for agentless
 * calls and sessions without a cwd.
 * @param request - the calling session's untrusted ask, plus any approval.
 * @param defaults - deployment mode, workspace root, and standing carve-outs.
 * @throws SandboxPolicyError when a request tries to widen without an approval.
 */
export function resolveSandboxPolicy(
  request: SandboxPolicyRequest,
  defaults: SandboxPolicyDefaults,
): SandboxExecutionPolicy {
  const approval = request.approval === undefined ? undefined : requireSandboxApproval(request.approval)

  const narrowed = requestedMode(request, defaults)
  const mode = approval?.mode ?? narrowed

  const workspaceRoot = normalizePath(request.cwd ?? defaults.workspaceRoot)
  if (!isAbsolutePath(workspaceRoot)) {
    throw new SandboxPolicyError(`Sandbox workspace root must be absolute, received '${workspaceRoot}'`)
  }

  assertRestrictions(request.entries ?? [])

  // Preserve the authority boundary instead of flattening all three sources
  // into one last-entry-wins list. grantLayers() intersects restrictions with
  // the standing policy, then applies only minted approvals as widenings.
  const grants = resolvedEntries(defaults, request, approval)
  const network = resolvedNetwork(defaults, request, approval)

  return Object.freeze({
    mode, workspaceRoot, network,
    ...(defaults.baseline === undefined ? {} : { baseline: defaults.baseline }),
    ...grants,
    ...(request.sessionId === undefined ? {} : { sessionId: request.sessionId }),
  })
}

/**
 * Narrow a resolved policy to the confining shape a provider accepts.
 * @returns the confining policy, or `undefined` under `danger-full-access`,
 *   whose consumer spawns its original argv and never calls the provider.
 */
export function confiningPolicy(policy: SandboxExecutionPolicy): SandboxPolicy | undefined {
  return isConfinedMode(policy.mode) ? (policy as SandboxPolicy) : undefined
}

/**
 * Narrow a policy toward a stricter mode without widening it. Used where a
 * consumer may tighten a caller's policy but must never loosen it.
 */
export function narrowPolicy(policy: SandboxExecutionPolicy, mode: SandboxMode): SandboxExecutionPolicy {
  const requested = modeAuthority(mode)
  return narrowsAuthority(modeAuthority(policy.mode), requested) ? Object.freeze({ ...policy, mode }) : policy
}

function requestedMode(request: SandboxPolicyRequest, defaults: SandboxPolicyDefaults): SandboxMode {
  // The ceiling is what the deployment and the session already allow. A request
  // is clamped to it; only an approval may raise it.
  const ceiling = request.sessionMode ?? defaults.mode
  if (!isSandboxMode(ceiling)) throw new SandboxPolicyError(`Unknown sandbox mode '${String(ceiling)}'`)
  const requested = request.mode
  if (requested !== undefined && !isSandboxMode(requested)) {
    throw new SandboxPolicyError(`Unknown sandbox mode '${String(requested)}'`)
  }
  const narrowed = requested !== undefined && narrowsAuthority(modeAuthority(ceiling), modeAuthority(requested))
    ? requested
    : ceiling
  return narrowed
}

function assertRestrictions(entries: readonly FileSystemEntry[]): void {
  for (const entry of entries) {
    if (entry.access === 'write') {
      throw new SandboxPolicyError(
        `A requested entry may not grant write access to '${entry.path}'; `
        + 'widening a policy requires an approval minted by approveSandboxEscalation()',
      )
    }
  }
}

function resolvedEntries(
  defaults: SandboxPolicyDefaults, request: SandboxPolicyRequest, approval: SandboxApproval | undefined,
) {
  const entries = orderEntries(defaults.entries ?? [])
  const restrictions = orderEntries(request.entries ?? [])
  const approvedEntries = orderEntries(approval?.entries ?? [])
  return {
    ...(entries.length === 0 ? {} : { entries }),
    ...(restrictions.length === 0 ? {} : { restrictions }),
    ...(approvedEntries.length === 0 ? {} : { approvedEntries }),
  }
}

function resolvedNetwork(
  defaults: SandboxPolicyDefaults, request: SandboxPolicyRequest, approval: SandboxApproval | undefined,
) {
  // Reach narrows the same way authority does, and widens only with approval.
  return approval?.network
    ?? narrowNetwork(defaults.network ?? 'allow-all', request.network)
}
