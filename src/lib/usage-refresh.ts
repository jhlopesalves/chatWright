import { writable } from 'svelte/store';

/** Single-flight refresh with one coalesced trailing read. A request arriving
 * during a read invalidates that result, so it cannot replace fresher accounting.
 * Failures have their own local state and never fail a successfully saved turn. */
export function createUsageRefresh<T>(load: () => Promise<T>) {
  const value = writable<T | null>(null);
  const error = writable('');
  let requested = 0;
  let running: Promise<void> | null = null;
  let disposed = false;
  async function drain() {
    let revision: number;
    do {
      revision = requested;
      try {
        const result = await load();
        if (!disposed && revision === requested) {
          value.set(result);
          error.set('');
        }
      } catch (failure) {
        if (!disposed && revision === requested)
          error.set(`Could not refresh Usage: ${String(failure)}`);
      }
    } while (!disposed && revision !== requested);
    running = null;
  }
  return {
    value: { subscribe: value.subscribe },
    error: { subscribe: error.subscribe },
    refresh(): Promise<void> {
      requested++;
      // Defer the read one microtask; callers can finish their own state update.
      return (running ??= Promise.resolve().then(drain));
    },
    dispose() {
      disposed = true;
      requested++;
    },
  };
}
