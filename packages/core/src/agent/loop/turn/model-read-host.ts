/** Attach the host promise and expose its reject function to the Rust abort listener. */
export function settleModelRead<T>(
  state: { reject: ((reason: unknown) => void) | undefined }, pending: Promise<T>,
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    state.reject = reject
    try {
      void pending.then(
        value => { state.reject = undefined; resolve(value) },
        error => { state.reject = undefined; reject(error) },
      )
    } catch (error) {
      state.reject = undefined
      reject(error)
    }
  })
}
