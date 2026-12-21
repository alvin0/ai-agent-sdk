export class LifecycleHookStop extends Error {
  readonly code = 'LIFECYCLE_HOOK_STOP'
}
export function hookStopped(reason: string): Error { return new LifecycleHookStop(reason) }