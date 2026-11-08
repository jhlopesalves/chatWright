import { writable } from 'svelte/store';
import type { Model } from './types';

export const modelKey = (model: Pick<Model, 'providerId' | 'id'>) =>
  `${model.providerId}:${model.id}`;
const favouriteKey = 'personal-chat-favourite-models-v1';
const recentKey = 'personal-chat-recent-models';
export interface ModelPreferences {
  favourites: string[];
  recent: string[];
}

/** One shared store; retain the existing recent-model key and provider-qualified IDs. */
export function createModelPreferences() {
  const read = (key: string, limit: number): string[] => {
    try {
      const value: unknown = JSON.parse(localStorage.getItem(key) ?? '[]');
      return Array.isArray(value)
        ? [
            ...new Set(
              value.filter(
                (v): v is string => typeof v === 'string' && /^(openai|openrouter):.+/.test(v),
              ),
            ),
          ].slice(0, limit)
        : [];
    } catch {
      return [];
    }
  };
  const load = (): ModelPreferences => ({
    favourites: read(favouriteKey, 1000),
    recent: read(recentKey, 8),
  });
  const store = writable<ModelPreferences>({ favourites: [], recent: [] }, (set) => {
    set(load());
    const sync = (event: StorageEvent) => {
      if (event.key === null || event.key === favouriteKey || event.key === recentKey) set(load());
    };
    window.addEventListener('storage', sync);
    return () => window.removeEventListener('storage', sync);
  });
  function change(field: keyof ModelPreferences, key: string, toggle: boolean) {
    store.update((value) => {
      const items = value[field];
      const next =
        toggle && items.includes(key)
          ? items.filter((item) => item !== key)
          : [key, ...items.filter((item) => item !== key)].slice(0, field === 'recent' ? 8 : 1000);
      try {
        localStorage.setItem(
          field === 'favourites' ? favouriteKey : recentKey,
          JSON.stringify(next),
        );
      } catch {
        // Preference writes may be unavailable; keep this session usable.
      }
      return { ...value, [field]: next };
    });
  }
  return {
    subscribe: store.subscribe,
    toggleFavourite: (model: Model) => change('favourites', modelKey(model), true),
    remember: (model: Model) => change('recent', modelKey(model), false),
  };
}

export const modelPreferences = createModelPreferences();
