/** Local development marks only. No telemetry, persistence or network traffic.
 * Navigation start (PerformanceNavigationTiming) is a separate browser boundary;
 * entry excludes the WebView/native process and the entry module's own loading. */
export function markStartup(stage: string): void {
  if (!import.meta.env.DEV || typeof performance.mark !== 'function') return;
  const name = `personal-chat:${stage}`;
  if (!performance.getEntriesByName(name).length) performance.mark(name);
}
