import { freezeClonedGraph } from '../../../../packages/core/src/internal/rust-host/history-freeze.ts'

export function recordFreezeGraph() {
  const visits: string[] = []
  const node = (name: string) => new Proxy<Record<string, unknown>>({}, {
    preventExtensions(target) {
      visits.push(name)
      return Reflect.preventExtensions(target)
    },
  })
  const root = node('root')
  const left = node('left')
  const right = node('right')
  const shared = node('shared')
  const behindFrozen = node('behindFrozen')
  const hidden = node('hidden')
  const callback = () => undefined
  root.left = left
  root.right = right
  root.fixed = Object.freeze({ behindFrozen })
  root.callback = callback
  Object.defineProperty(root, 'hidden', { value: hidden })
  left.shared = shared
  right.shared = shared
  shared.root = root

  return {
    returnedRoot: freezeClonedGraph(root) === root,
    visits,
    frozen: {
      left: Object.isFrozen(left),
      right: Object.isFrozen(right),
      shared: Object.isFrozen(shared),
      behindFrozen: Object.isFrozen(behindFrozen),
      hidden: Object.isFrozen(hidden),
      callback: Object.isFrozen(callback),
    },
  }
}
