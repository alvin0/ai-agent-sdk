import { effectReceipt } from "./run-effect-binding.ts"

// Each key describes only the current wave, never an object or a slot identity.
function grants(key: string) {
  const replies = new Map<number, number>()
  return (bits: number) => {
    let reply = replies.get(bits)
    if (reply === undefined) {
      reply = effectReceipt<number>(key, bits)
      replies.set(bits, reply)
    }
    return reply
  }
}

export const waveGrant = grants("waveGrant")
export const slotGrant = grants("slotGrant")
