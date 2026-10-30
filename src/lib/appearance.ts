/** Device preferences are independent of SQLite settings and unsaved form edits. */
export interface AppearancePreferences {
  theme: 'system' | 'light' | 'dark';
  textSize: 'small' | 'default' | 'large';
  contentWidth: 'compact' | 'comfortable' | 'wide';
}

export const appearanceKey = 'personal-chat-appearance-v1';
export const defaultAppearance: AppearancePreferences = {
  theme: 'system',
  textSize: 'default',
  contentWidth: 'comfortable',
};

export function loadAppearance(): AppearancePreferences {
  try {
    const saved = JSON.parse(localStorage.getItem(appearanceKey) ?? 'null');
    return {
      theme: ['system', 'light', 'dark'].includes(saved?.theme)
        ? saved.theme
        : defaultAppearance.theme,
      textSize: ['small', 'default', 'large'].includes(saved?.textSize)
        ? saved.textSize
        : defaultAppearance.textSize,
      contentWidth: ['compact', 'comfortable', 'wide'].includes(saved?.contentWidth)
        ? saved.contentWidth
        : defaultAppearance.contentWidth,
    };
  } catch {
    return { ...defaultAppearance };
  }
}

/** CSS handles system-theme changes without storing the resolved OS theme. */
export function applyAppearance(preferences: AppearancePreferences): void {
  const root = document.documentElement;
  root.dataset.theme = preferences.theme;
  root.dataset.chatTextSize = preferences.textSize;
  root.dataset.chatWidth = preferences.contentWidth;
}

export function saveAppearance(preferences: AppearancePreferences): boolean {
  applyAppearance(preferences);
  try {
    localStorage.setItem(appearanceKey, JSON.stringify(preferences));
    return true;
  } catch {
    return false;
  }
}
