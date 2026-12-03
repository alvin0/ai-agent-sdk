import { createRequire } from 'node:module'

export const nodeRuntime = [createRequire(import.meta.url), process.platform]
