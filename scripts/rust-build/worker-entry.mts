import { appendFileSync } from 'node:fs'
import { expect } from 'vitest'

// A worker that dies during collection or execution cannot run its afterAll.
const log = process.env.SDK_TEST_RUST_DISPATCH
const file = expect.getState().testPath
if (log && file) appendFileSync(log + '.workers', JSON.stringify({ file, pid: process.pid }) + '\n')
