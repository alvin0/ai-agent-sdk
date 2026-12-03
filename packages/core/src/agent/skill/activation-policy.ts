import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { SkillResourceBase } from './definition.ts'

export const Activation = { unavailable: 0, changed: 1, activate: 2 } as const
export const Restore = { unavailable: 0, ownerChanged: 1, resourceChanged: 2, restore: 3 } as const

export function activationTransition(loaded: boolean, revisionMatches: boolean): number {
  const runtime = getRustRuntime()
  if (runtime !== undefined) return runtime.skillActivationTransition(loaded, revisionMatches)
  if (!loaded) return Activation.unavailable
  return revisionMatches ? Activation.activate : Activation.changed
}

export function restoreDecision(available: boolean, ownerMatches: boolean, resourceMatches: boolean): number {
  const runtime = getRustRuntime()
  if (runtime !== undefined) return runtime.skillRestoreDecision(available, ownerMatches, resourceMatches)
  if (!available) return Restore.unavailable
  if (!ownerMatches) return Restore.ownerChanged
  return resourceMatches ? Restore.restore : Restore.resourceChanged
}

type ResourceLocation = { readonly resourceBase?: SkillResourceBase }

export function sameSkillResource(left: ResourceLocation, right: ResourceLocation): boolean {
  return left.resourceBase?.kind === right.resourceBase?.kind
    && left.resourceBase?.value === right.resourceBase?.value
}
