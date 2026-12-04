const progressFrame = /\bat .*packages\/core\/(?:dist\/agent\/team\/managed-progress\.js|src\/agent\/team\/managed-progress\.ts):\d+:\d+/

/** Match the progress scheduler in original and source-mapped stacks. */
export function isProgressTimer(stack: string): boolean {
  return stack.split(/\n| \| /).some(frame => progressFrame.test(frame.replaceAll('\\', '/')))
}
