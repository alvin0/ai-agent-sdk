import { libraryBuild } from '../../scripts/build-config.ts'

export default libraryBuild({
  entry: {
    index: 'src/index.ts',
    client: 'src/client.ts',
    server: 'src/server.ts',
    'internal/rust-runtime/index': 'src/internal/rust-runtime/index.ts',
  },
  runtime: 'universal',
})
