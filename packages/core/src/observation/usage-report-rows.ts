/** SDK-created records contain detached attempt and coverage fields suitable for batching. */
const detachedReports = new WeakSet<object>()

export function trackUsageReportRow<Report extends object>(report: Report): Report {
  detachedReports.add(report)
  return report
}

export function isUsageReportRow(report: object): boolean {
  return detachedReports.has(report)
}
