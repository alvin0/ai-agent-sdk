export { workStamp, runWorkClock } from "./run-clock-sample.ts"
export const turnWorkLimit = (value: number | "auto" | undefined) => value === "auto" ? undefined : value
