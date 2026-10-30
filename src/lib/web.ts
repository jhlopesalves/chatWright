import type { Model, WebMode, WebSource } from './types';

/** Catalogue provenance is authoritative; names never establish tool compatibility. */
export function supportsWeb(model: Model | undefined): boolean {
  return (
    model?.metadata?.web?.supportsWebSearch === true &&
    (model.providerId !== 'openrouter' || model.metadata.web.supportsTools === true)
  );
}

export function webCompatibilityError(model: Model | undefined, mode: WebMode = 'off'): string {
  if (mode !== 'auto' || supportsWeb(model)) return '';
  return model?.providerId === 'openrouter'
    ? 'Web unavailable for this model/route. The selected route does not expose compatible tool use. Choose a compatible model or set Web to Off.'
    : 'Web unavailable for this model/route. Web-search compatibility is unsupported or unverified. Choose a compatible model or set Web to Off.';
}

/** Source links are untrusted data and never use mail, file or custom protocols. */
export function safeWebUrl(value: string): string | null {
  if (value.length > 8192 || /[\u0000-\u0020\u007f]/.test(value)) return null;
  try {
    const url = new URL(value);
    return ['https:', 'http:'].includes(url.protocol) &&
      url.hostname &&
      !url.username &&
      !url.password
      ? url.href
      : null;
  } catch {
    return null;
  }
}

export interface DisplaySource {
  url: string;
  title: string;
  hostname: string;
  number: number;
  cited: boolean;
}

/** Keep provider ordering and collapse only URL identities normalised by the URL parser. */
export function displaySources(sources: WebSource[]): {
  sources: DisplaySource[];
  byId: Map<string, DisplaySource>;
} {
  const ordered: DisplaySource[] = [];
  const byUrl = new Map<string, DisplaySource>();
  const byId = new Map<string, DisplaySource>();
  for (const source of [...sources].sort((a, b) => a.position - b.position)) {
    const url = safeWebUrl(source.url);
    if (!url) continue;
    let entry = byUrl.get(url);
    const hostname = new URL(url).hostname;
    if (!entry) {
      entry = {
        url,
        title: source.title?.trim() || hostname,
        hostname,
        number: ordered.length + 1,
        cited: source.cited,
      };
      ordered.push(entry);
      byUrl.set(url, entry);
    } else {
      entry.cited ||= source.cited;
      if (entry.title === entry.hostname && source.title?.trim()) entry.title = source.title.trim();
    }
    byId.set(source.id, entry);
  }
  return { sources: ordered, byId };
}
