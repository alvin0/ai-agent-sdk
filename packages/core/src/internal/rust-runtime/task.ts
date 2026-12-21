// @generated from rust/core/src/public_types by scripts/generate-public-types.mjs

export interface RustTask {
  runOwned?(args: [RustTask, object, object, (error: unknown) => boolean]): Promise<unknown>;
  poll(): string;
  requestBody(id: number): Uint8Array<ArrayBuffer> | null;
  completeJson(id: number, json: string): void;
  completeBytes(id: number, bytes: Uint8Array | null): void;
  fail(id: number, json: string): void;
  abort(json: string): void;
  free(): void;
}

export type RustSyncDispatch = (kind: string, payload: string) => string | Uint8Array

export interface PreparedProviderBody {
  task(input: string, sync?: RustSyncDispatch): RustTask;
}

interface ProgramWaitState {
  start(): number;
  release(id: number): boolean;
  subscribe(id: number): number;
  unsubscribe(id: number): void;
  nextSubscriber(id: number): number;
  timer(remaining: number, now: number): number;
  timerEvent(id: number, waiting: boolean, now: number): number;
  dropTimer(id: number): void;
}

interface RuntimeJournalState {
  policy(operation: string, input: string): string;
  task(operation: string, input: string): RustTask;
}

export interface RustTaskBindings {
  runJsRustTask(args: [RustTask, object, object, (error: unknown) => boolean]): Promise<unknown>;
  sdkJsGlue(method: string, args: unknown[], hooks: object): unknown;
  providerHttpJsBridge(method: string, args: unknown[], hooks: object): unknown;
  readonly RuntimeJournalState: new (options: string) => RuntimeJournalState;
  readonly RustTask: {
    readonly prototype: RustTask;
  };
  sseCollect(requestJson: string, limitsJson: string, sync?: RustSyncDispatch, body?: Uint8Array | null): RustTask;
  teamRemoteTask(maxBytes: number): RustTask;
  teamWakeTask(): RustTask;
  teamDeadlineTask(input: string): RustTask;
  teamManagedJoinTask(): RustTask;
  teamWorkerTask(operation: string): RustTask;
  observationCompanionVersion?(): number;
  observationTask(operation: string, input: string): RustTask;
  observationPolicy(operation: string, input: string, effect: (kind: string, payload: string) => string): string;
  modelRuntimePolicy(operation: string, input: string, effect: (kind: string, payload: string) => string): string;
  agentTurnTask(): RustTask;
  agentRoundTask(input: string): RustTask;
  modelStreamTask?(input: string, sync?: RustSyncDispatch): RustTask;
  modelRuntimeDecision?(operation: number, read: (fact: number) => number): number;
  failoverCooldown?(code: string, delay: number): number;
  decisionTask?(input: string, sync?: RustSyncDispatch): RustTask;
  decisionPolicy?(operation: string, input: string): string;
  providerHttp(input: string, sync?: RustSyncDispatch): RustTask;
  agentDefinitionTask(input: string, sync?: RustSyncDispatch): RustTask;
  readonly PreparedProviderBody: {
    create(): PreparedProviderBody;
  };
  providerEndpointPolicyVersion?(): number;
  providerHttpPolicy(operation: string, input: string, effect: (kind: string, payload: string) => string): string;
  embeddingCall(input: string, sync?: RustSyncDispatch): RustTask;
  codeModeCall(operation: string, args: string): string;
  codeModeRun(input: string): RustTask;
  toolPolicy(operation: string, input: string): string;
  toolCallback(callback: string): RustTask;
  toolParallel(input: string): RustTask;
  readonly ProgramWaitState: new () => ProgramWaitState;
  toolTimer(milliseconds: number): RustTask;
  agentTask(operation: string, input: string, sync?: RustSyncDispatch): RustTask;
  callHost(callback: string, payloadJson: string): RustTask;
}
