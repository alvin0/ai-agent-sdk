import { verifyDispatch } from '../../scripts/rust-build/suite-coverage.mts'

const [dir, count] = process.argv.slice(2)
if (!dir || !count || !/^[1-9]\d*$/.test(count)) throw new Error('Expected a directory and a positive shard count')
for (const backend of ['native', 'wasm']) verifyDispatch(dir, backend, Number(count))
