// VM dump uses JSON conversion for objects. Validate in the guest before dump
// can remove undefined fields or turn NaN into null.
export function encodeGuestProjection(vm, value, maxBytes) {
  if (vm.typeof(value) === 'undefined') throw new Error('PROGRAM_NO_RESULT: End with return <json>')
  const source = `value => __encodeArguments(value, ${maxBytes}, 'NON_JSON_VALUE')`
  const serializer = vm.evalCode(source)
  if (serializer.error) { serializer.error.dispose(); throw new Error('NON_JSON_VALUE: serializer unavailable') }
  try {
    const encoded = vm.callFunction(serializer.value, vm.undefined, value)
    if (encoded.error) {
      const error = vm.dump(encoded.error)
      encoded.error.dispose()
      throw new Error(String(error?.message ?? 'NON_JSON_VALUE'))
    }
    try { return vm.getString(encoded.value) } finally { encoded.value.dispose() }
  } finally { serializer.value.dispose() }
}

export function projectionFailureCode(error) {
  return { stage: 'projection', reported: error instanceof Error ? error.message.slice(0, 64) : '' }
}

// Stop at settlement before running detached jobs. Prelude jobs retain their setup semantics.
export function settledState(vm, program, setup) {
  if (setup) {
    const jobs = vm.runtime.executePendingJobs()
    if (jobs.error) return { type: 'rejected', error: jobs.error }
    jobs.dispose()
  }
  let state = vm.getPromiseState(program)
  while (state.type === 'pending' && vm.runtime.hasPendingJob()) {
    const jobs = vm.runtime.executePendingJobs(1)
    if (jobs.error) return { type: 'rejected', error: jobs.error }
    jobs.dispose()
    state = vm.getPromiseState(program)
  }
  return state
}
