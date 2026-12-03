import { type A2AStream, getA2ARustRuntime } from '../internal/rust-runtime/index.ts'

export const enum StreamAdmission { Accepted, EventLimit, ByteLimit }
export const enum StreamEvent { Task = 1, Message, Status, Artifact }
export const enum StreamStatus { Undefined, Null, Completed, Other }
export const enum TaskId { Unknown, Empty, Present }
export const enum ResultKind { Missing, Message, MessageTask, Task, Updates, NeedsTaskId }
export const enum ResultFlag {
  Kind = 7,
  Succeeded = 8,
  ArtifactText = 16,
  StatusText = 32,
}

export function createStreamPolicy(maxEvents: number, maxBytes: number): A2AStream {
  const rust = getA2ARustRuntime()
  return rust === undefined ? new TypeScriptStream(maxEvents, maxBytes) : new rust.A2AStream(maxEvents, maxBytes)
}

class TypeScriptStream implements A2AStream {
  private events = 0
  private bytes = 0
  private status = StreamStatus.Undefined
  private taskStatus: StreamStatus | undefined
  private message = false
  private artifactText = false
  private statusText = false

  constructor(private readonly maxEvents: number, private readonly maxBytes: number) {}

  event(bytes: number): number {
    this.events++
    this.bytes += bytes
    if (this.events > this.maxEvents) return StreamAdmission.EventLimit
    return this.bytes > this.maxBytes ? StreamAdmission.ByteLimit : StreamAdmission.Accepted
  }

  observe(kind: StreamEvent, status: StreamStatus, hasText: boolean): void {
    switch (kind) {
      case StreamEvent.Task:
        this.taskStatus = status
        this.status = status
        break
      case StreamEvent.Message:
        this.message = true
        break
      case StreamEvent.Status:
        this.status = status
        this.statusText ||= hasText
        break
      case StreamEvent.Artifact:
        this.artifactText ||= hasText
        break
    }
  }

  result(taskId: TaskId): number {
    const kind = this.kind(taskId)
    const status = kind === ResultKind.Task && this.status <= StreamStatus.Null ? this.taskStatus : this.status
    const success = status === StreamStatus.Completed ? ResultFlag.Succeeded : 0
    if (this.artifactText) return kind | success | ResultFlag.ArtifactText
    return kind | success | (this.statusText ? ResultFlag.StatusText : 0)
  }

  private kind(taskId: TaskId): ResultKind {
    if (this.message && this.status === StreamStatus.Undefined) return ResultKind.Message
    if (!this.message && this.taskStatus !== undefined) return ResultKind.Task
    if (taskId === TaskId.Unknown) return ResultKind.NeedsTaskId
    if (this.message) return taskId === TaskId.Empty ? ResultKind.Message : ResultKind.MessageTask
    return taskId === TaskId.Empty ? ResultKind.Missing : ResultKind.Updates
  }
}
