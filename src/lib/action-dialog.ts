import { writable } from 'svelte/store';

export interface ActionRequest {
  title: string;
  description: string;
  confirmLabel: string;
  destructive?: boolean;
  inputLabel?: string;
  initialValue?: string;
  requiredPhrase?: string;
  onDelete?: () => void;
}

/** Owns the one application action dialog and its pending answer. Replacing a
 * request or destroying the app settles the old promise as cancellation. */
export function createActionDialog() {
  const current = writable<ActionRequest | null>(null);
  let resolve: ((answer: string | null) => void) | null = null;
  let disposed = false;
  function answer(value: string | null) {
    const pending = resolve;
    resolve = null;
    current.set(null);
    pending?.(value);
  }
  return {
    current: { subscribe: current.subscribe },
    ask(request: ActionRequest): Promise<string | null> {
      answer(null);
      if (disposed) return Promise.resolve(null);
      return new Promise((done) => {
        resolve = done;
        current.set(request);
      });
    },
    answer,
    dispose() {
      disposed = true;
      answer(null);
    },
  };
}
