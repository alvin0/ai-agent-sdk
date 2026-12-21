// @generated from rust/core/src/public_types by scripts/generate-public-types.mjs

export interface TeamOrderedSlots {
  allocate(): number;
  clear(): void;
  insert(slot: number): void;
  retain(slot: number, limit: number): number;
  remove(slot: number): boolean;
  slots(): Uint32Array;
  drain(limit: number): Uint32Array;
  free?(): void;
}

export interface ManagedSpawnOrder {
  enqueue(): number;
  cancel(id: number): boolean;
  shift(free: number): number;
}

export interface ManagedBatchState {
  assign(slot: number): void;
  update(slot: number, status: number, usable: boolean): boolean;
  view(): Uint32Array;
}

export interface TeamRosterState {
  apply(command: string): string;
  free?(): void;
}

export interface ManagedTeamBindings {
  readonly TeamRosterState: new (id: string, limit: number) => TeamRosterState;
  managedDependenciesReady(count: number, read: (index: number, fact: number) => number): boolean;
  managedDependentReleasePlan(count: number, read: (index: number, fact: number) => number): Uint32Array;
  readonly TeamOrderedSlots: new () => TeamOrderedSlots;
  readonly ManagedSpawnOrder: new () => ManagedSpawnOrder;
  readonly ManagedBatchState: new () => ManagedBatchState;
}
