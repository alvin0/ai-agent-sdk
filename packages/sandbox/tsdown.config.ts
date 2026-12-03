import { libraryBuild } from '../../scripts/build-config.ts'

export default libraryBuild({
  entry: {
    index: 'src/index.ts',
    'internal/rust-runtime/index': 'src/internal/rust-runtime/index.ts',
  },
  runtime: 'universal',
})
