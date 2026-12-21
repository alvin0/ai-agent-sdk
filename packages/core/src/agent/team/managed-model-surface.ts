import type { TeamPort } from './contracts.ts'
import { connectModelSurface, type SurfaceHost } from './rust-model-surface-host.ts'

export class ManagedModelSurface {
  readonly port: TeamPort
  readonly legacyPort: TeamPort
  constructor(host: SurfaceHost) {
    const { port, legacyPort } = connectModelSurface(host)
    this.port = port
    this.legacyPort = legacyPort
  }
}