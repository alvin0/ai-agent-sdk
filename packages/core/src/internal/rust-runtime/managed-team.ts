export interface ManagedSpawnOrder {
  enqueue(): number
  cancel(id: number): boolean
  shift(free: number): number
}

export interface ManagedBatchState {
  assign(slot: number): void
  update(slot: number, status: number, usable: boolean): boolean
  view(): Uint32Array
}

export interface TeamResultClaims {
  claim(recipient: number, worker: number, outcome: number): boolean
  isClaimed(recipient: number, worker: number, outcome: number): boolean
  release(recipient: number, worker: number, outcome: number): number
  forgetRecipient(recipient: number): void
  forgetWorker(worker: number): Float64Array
  clear(): void
}

export interface ManagedTeamBindings {
  managedDependenciesReady(count: number, read: (index: number, fact: number) => number): boolean
  managedDependentReleasePlan(count: number, read: (index: number, fact: number) => number): Uint32Array
  readonly ManagedSpawnOrder: new () => ManagedSpawnOrder
  readonly ManagedBatchState: new () => ManagedBatchState
}
