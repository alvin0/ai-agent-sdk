// The template contains only Rust metadata and stateless binding functions.
// Keep receiver state private to each pair of detached public methods.
interface StoreTemplate {
  readonly kind: string
  readonly apiVersion: number
  readonly id: string
  readonly label: string
  readonly revision: number
  read(state: unknown, options: unknown): unknown
  commit(state: unknown, input: unknown, options: unknown): unknown
}

export function materializeMemoryStore(this: unknown, template: StoreTemplate, file: unknown, runner: unknown) {
  const { kind, apiVersion, id, label, revision, read, commit } = template
  const state = { file, revision, hooks: this, runner }
  return Object.freeze({ kind, apiVersion, id, label, read: read.bind(undefined, state),
    commit: commit.bind(undefined, state) })
}
