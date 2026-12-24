import { effectReceipt } from "./run-effect-binding.ts"
import type { TurnHooks } from "../../agent/loop/types.ts"
import type { HistorySnapshot } from "../../agent/history/types.ts"

export function snapshotHooks(hooks: TurnHooks | undefined, snapshot: () => HistorySnapshot): TurnHooks {
  const beforeCompletion = hooks?.beforeCompletion
  return {
    ...hooks,
    beforeStep(context) {
      const captured = snapshot()
      return effectReceipt<ReturnType<NonNullable<TurnHooks["beforeStep"]>>>("beforeStep", hooks,
        { ...context, snapshot: captured })
    },
    checkpoint(context) {
      const captured = snapshot()
      return hooks?.checkpoint?.({ ...context, snapshot: captured })
    },
    ...(beforeCompletion === undefined ? {} : {
      beforeCompletion: (context: Parameters<typeof beforeCompletion>[0]) =>
        beforeCompletion.call(hooks, { ...context, snapshot: snapshot() }),
    }),
    onTurnEnd(context) {
      const captured = snapshot()
      return hooks?.onTurnEnd?.({ ...context, snapshot: captured })
    },
  }
}
