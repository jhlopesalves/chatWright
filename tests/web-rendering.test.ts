import { afterEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { openUrl } from '@tauri-apps/plugin-opener';
import { renderCitedMarkdown } from '../src/lib/markdown';
import { displaySources, safeWebUrl, supportsWeb } from '../src/lib/web';
import ChatMessage from '../src/components/ChatMessage.svelte';
import WebControl from '../src/components/WebControl.svelte';
import SettingsEditor from '../src/components/SettingsEditor.svelte';
import UsagePanel from '../src/components/UsagePanel.svelte';
import { applyAppearance, defaultAppearance } from '../src/lib/appearance';
import {
  citation,
  webMessage,
  webSource,
  webModel,
  incompatibleWebModel,
  webSettings,
  webUsage,
} from './web-fixtures';

vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn(async () => {}) }));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  applyAppearance(defaultAppearance);
});

test.each(['ASCII', 'Café déjà vu', '😀 𐐀 non-BMP', '**Café 😀**', '*Heading 𐐀*'])(
  'scalar citation span preserves %s and adds an adjacent link',
  (text) => {
    const result = renderCitedMarkdown(text, [citation(text)], [webSource]);
    expect(result.omitted).toBe(0);
    const document = new DOMParser().parseFromString(result.html, 'text/html');
    const anchor = document.querySelector<HTMLAnchorElement>('.web-citation')!;
    expect(anchor.href).toBe(webSource.url);
    expect(anchor.textContent).toBe('[1]');
    expect(document.body.textContent?.trim()).toBe(text.replaceAll('*', '') + '[1]');
  },
);

test('a scalar endpoint inside plain text follows the exact substring after emoji', () => {
  const text = 'Café 😀 𐐀 first. Remaining text.';
  const span = 'Café 😀 𐐀 first.';
  const { html, omitted } = renderCitedMarkdown(text, [citation(span)], [webSource]);
  expect(omitted).toBe(0);
  expect(new DOMParser().parseFromString(html, 'text/html').body.textContent?.trim()).toBe(
    'Café 😀 𐐀 first.[1] Remaining text.',
  );
});

test.each([
  ['## **Heading**', '**Heading**'],
  ['- **List item**', '**List item**'],
  ['| A | B |\n|---|---|\n| **Café 😀** | x |', '**Café 😀**'],
  ['[Documentation](https://example.com) is current.', '[Documentation](https://example.com)'],
])('citations coexist with Markdown structure: %s', (text, span) => {
  const start = text.indexOf(span);
  const c = {
    ...citation(span),
    startIndex: Array.from(text.slice(0, start)).length,
    endIndex: Array.from(text.slice(0, start + span.length)).length,
  };
  const result = renderCitedMarkdown(text, [c], [webSource]);
  expect(result.omitted).toBe(0);
  const doc = new DOMParser().parseFromString(result.html, 'text/html');
  expect(doc.querySelectorAll('.web-citation')).toHaveLength(1);
  expect(doc.querySelector('a a')).toBeNull();
  if (text.startsWith('|'))
    expect(doc.querySelector('table td .web-citation'), result.html).toBeTruthy();
  if (text.startsWith('##')) expect(doc.querySelector('h2 .web-citation')).toBeTruthy();
});

test.each(['`code`', '```python\nprint("Café 😀")\n```', '<script>alert(1)</script>'])(
  'annotations overlapping %s fail safely without inserting into code/HTML',
  (text) => {
    const result = renderCitedMarkdown(text, [citation(text)], [webSource]);
    expect(result.omitted).toBe(1);
    expect(result.html).not.toContain('web-citation');
    expect(result.html).not.toContain('<script>');
  },
);

test('invalid ranges, unknown units, missing sources and dangerous URLs never create markers', () => {
  const text = 'Preserved answer';
  const c = citation(text);
  const result = renderCitedMarkdown(
    text,
    [
      { ...c, startIndex: -1 },
      { ...c, endIndex: 999 },
      { ...c, startIndex: 2.5 },
      { ...c, sourceId: 'missing' },
      { ...c, indexUnit: 'utf-8' as typeof c.indexUnit },
    ],
    [webSource],
  );
  expect(result.omitted).toBe(5);
  expect(result.html).toContain(text);
  expect(
    renderCitedMarkdown(text, [c], [{ ...webSource, url: 'javascript:alert(1)' }]).omitted,
  ).toBe(1);
  expect(
    renderCitedMarkdown(text, [{ ...c, startIndex: null, endIndex: null }], [webSource]).html,
  ).not.toContain('web-citation');
});

test('source identities collapse duplicates while repeated citation spans remain', () => {
  const second = { ...webSource, id: 's2', position: 1 };
  const text = 'First. Second.';
  const result = renderCitedMarkdown(
    text,
    [citation('First.'), { ...citation(text, 's2', 1), startIndex: 7 }],
    [webSource, second],
  );
  const doc = new DOMParser().parseFromString(result.html, 'text/html');
  expect(doc.querySelectorAll('.web-citation')).toHaveLength(2);
  expect(doc.querySelectorAll('.web-citation')[1].textContent).toBe('[1]');
  expect(displaySources([webSource, second]).sources).toHaveLength(1);
});

test.each([
  'javascript:alert(1)',
  'data:text/html,x',
  'file:///tmp/test',
  'custom:foo',
  '/relative',
])('%s cannot open through Sources', (url) => expect(safeWebUrl(url)).toBeNull());
test('model names and ordinary compatibility do not establish web support', () => {
  expect(supportsWeb({ ...webModel, name: 'GPT Claude Gemini', metadata: {} })).toBe(false);
  expect(
    supportsWeb({
      ...webModel,
      metadata: { web: { supportsWebSearch: true, supportsTools: false } },
    }),
  ).toBe(false);
});

test.each(['light', 'dark'] as const)(
  'inline citations and Sources safely use the opener in %s theme',
  async (theme) => {
    applyAppearance({ ...defaultAppearance, theme });
    const duplicate = { ...webSource, id: 'duplicate', position: 1 };
    render(ChatMessage, {
      message: { ...webMessage, web: { ...webMessage.web!, sources: [webSource, duplicate] } },
    });
    const u = userEvent.setup();
    await u.click(screen.getByRole('link', { name: /Source 1/ }));
    expect(openUrl).toHaveBeenCalledExactlyOnceWith(webSource.url);
    const disclosure = screen.getByRole('button', { name: 'Sources · 1' });
    expect(disclosure.getAttribute('aria-expanded')).toBe('false');
    await u.click(disclosure);
    const list = screen.getByRole('list', { name: 'Web sources' });
    expect(within(list).getAllByRole('listitem')).toHaveLength(1);
    await u.click(within(list).getByRole('link', { name: 'Current documentation' }));
    expect(openUrl).toHaveBeenCalledTimes(2);
    expect(list.textContent).not.toMatch(/token|billing|cost|reported/i);
    expect(screen.queryByText(/included in the reported request total/)).toBeNull();
    await u.click(screen.getByRole('button', { name: 'Request details' }));
    expect(screen.getByText(/included in the reported request total/)).toBeTruthy();
  },
);

test('hostile source titles remain text, with no HTML elements or automatic page retrieval', async () => {
  render(ChatMessage, {
    message: {
      ...webMessage,
      web: {
        ...webMessage.web!,
        sources: [{ ...webSource, title: '<img src=x onerror=alert(1)>' }],
      },
    },
  });
  await userEvent.setup().click(screen.getByRole('button', { name: 'Sources · 1' }));
  expect(screen.getByText('<img src=x onerror=alert(1)>')).toBeTruthy();
  expect(document.querySelector('img')).toBeNull();
  expect(openUrl).not.toHaveBeenCalled();
});

test('web enabled without search does not claim web use', () => {
  render(ChatMessage, {
    message: {
      ...webMessage,
      web: {
        ...webMessage.web!,
        used: false,
        sources: [],
        citations: [],
        activity: [],
        searchCalls: 0,
      },
    },
  });
  expect(document.querySelector('.message-web-meta')).toBeNull();
  expect(screen.queryByRole('button', { name: /Sources/ })).toBeNull();
});

test('copied web-grounded history keeps sources and omits charges', async () => {
  render(ChatMessage, {
    message: {
      ...webMessage,
      historyCopy: true,
      provenance: 'branch_copy' as const,
      usageLocal: false,
    },
  });
  await userEvent.setup().click(screen.getByRole('button', { name: 'Sources · 1' }));
  expect(screen.getByRole('link', { name: 'Current documentation' })).toBeTruthy();
  expect(screen.queryByText('Copied history')).toBeNull();
  expect(document.body.textContent).not.toContain('$0.0274');
});

test('Web control is keyboard accessible, visibly Auto and permits explicit Off after incompatibility', async () => {
  const onChange = vi.fn();
  const view = render(WebControl, { mode: 'off', model: webModel, onChange });
  const u = userEvent.setup();
  screen.getByRole('button', { name: 'Web: Off' }).focus();
  await u.keyboard('{Enter}');
  expect(onChange).toHaveBeenCalledWith('auto');
  await view.rerender({ mode: 'auto', model: incompatibleWebModel, onChange });
  expect(screen.getByRole('button', { name: 'Web: Auto' }).getAttribute('aria-pressed')).toBe(
    'true',
  );
  await u.click(screen.getByRole('button', { name: 'Web: Auto' }));
  expect(onChange).toHaveBeenLastCalledWith('off');
  await view.rerender({ mode: 'off', model: incompatibleWebModel, onChange });
  expect(screen.getByRole('button', { name: 'Web: Off' })).toHaveProperty('disabled', true);
});

test('Web settings expose only supported engines and bounded budgets, and save them with existing settings', async () => {
  const onSave = vi.fn(async () => {});
  render(SettingsEditor, { settings: webSettings, onSave, onClose: vi.fn(), onRefresh: vi.fn() });
  const u = userEvent.setup();
  await u.click(screen.getByRole('button', { name: 'Web', exact: true }));
  const engine = screen.getByLabelText('OpenRouter search engine');
  await u.click(engine);
  expect(screen.getAllByRole('option').map((o) => o.textContent)).toEqual([
    'Auto',
    'Native',
    'Exa',
    'Parallel',
    'Perplexity',
  ]);
  await u.click(screen.getByRole('option', { name: 'Parallel', exact: true }));
  expect(screen.queryByLabelText('Maximum web tool calls per response')).toBeNull();
  await u.click(screen.getByRole('button', { name: 'Advanced', exact: true }));
  await u.click(screen.getByLabelText('Maximum web tool calls per response'));
  expect(screen.getAllByRole('option').map((o) => o.textContent)).toEqual(['1', '3', '5']);
  await u.click(screen.getByRole('option', { name: '5', exact: true }));
  await u.click(screen.getByRole('button', { name: 'Save changes' }));
  expect(onSave).toHaveBeenCalledWith('', 30, null, null, 'parallel', 5);
  expect(screen.getByText(/may send search queries/)).toBeTruthy();
});

test('Usage distinguishes availability, actual searches and inseparable reported totals', () => {
  render(UsagePanel, {
    conversation: webUsage,
    day: null,
    month: webUsage,
    budget: 30,
    onClose: vi.fn(),
  });
  const section = screen.getByRole('region', { name: 'Web usage for selected scope' });
  expect(within(section).getByText('Web searches').parentElement?.textContent).toBe(
    'Web searches1',
  );
  expect(within(section).getByText('Web-enabled responses').parentElement?.textContent).toContain(
    '2',
  );
  expect(screen.getByText(/no separate web-cost breakdown/)).toBeTruthy();
  expect(screen.getAllByText('$0.0274 reported')).toHaveLength(2);
});

test.each(['[1]', '\uE200cite\uE202turn0search0\uE201'])(
  'a verified provider citation marker %s renders once and leaves canonical text intact',
  (marker) => {
    const text = `Café 😀 𐐀 ${marker} after.`;
    const start = Array.from('Café 😀 𐐀 ').length;
    const annotations = [
      { ...citation(marker), startIndex: start, endIndex: start + Array.from(marker).length },
    ];
    const rendered = renderCitedMarkdown(text, annotations, [webSource]);
    const doc = new DOMParser().parseFromString(rendered.html, 'text/html');
    expect(rendered.omitted).toBe(0);
    expect(doc.querySelectorAll('.web-citation')).toHaveLength(1);
    expect(doc.body.textContent?.trim()).toBe('Café 😀 𐐀 [1] after.');
    expect(text).toBe(`Café 😀 𐐀 ${marker} after.`);
  },
);

test.each([
  'https://u:p@example.org',
  'https://example.org/\n',
  `https://example.org/${'x'.repeat(8192)}`,
])('untrusted source URL case %# is rejected before opening', (url) =>
  expect(safeWebUrl(url)).toBeNull(),
);

test('the persisted numeric tool-call budget has its default selected in the custom Select', async () => {
  render(SettingsEditor, {
    settings: webSettings,
    onSave: vi.fn(),
    onClose: vi.fn(),
    onRefresh: vi.fn(),
  });
  await userEvent.setup().click(screen.getByRole('button', { name: 'Web', exact: true }));
  const user = userEvent.setup();
  await user.click(screen.getByRole('button', { name: 'Advanced', exact: true }));
  await user.click(screen.getByLabelText('Maximum web tool calls per response'));
  expect(screen.getByRole('option', { name: '3', exact: true }).getAttribute('aria-selected')).toBe(
    'true',
  );
});

test('an inseparable web split does not make a reported total partial', async () => {
  render(ChatMessage, {
    message: {
      ...webMessage,
      web: {
        ...webMessage.web!,
        cost: {
          ...webMessage.web!.cost,
          unknown: true,
          includedInReportedTotal: true,
        },
      },
    },
  });
  expect(screen.queryByText('$0.0274 reported')).toBeNull();
  await userEvent.setup().click(screen.getByRole('button', { name: 'Request details' }));
  expect(screen.getByText('$0.0274 reported')).toBeTruthy();
  expect(document.body.textContent).not.toContain('(partial)');
  expect(document.body.textContent).not.toContain('Web cost unknown');
});

test('a known model amount with unknown separate web cost is explicitly partial', async () => {
  render(ChatMessage, {
    message: {
      ...webMessage,
      costSource: 'local-estimate',
      reportedCostUsd: null,
      estimatedCostUsd: 0.01,
      web: {
        ...webMessage.web!,
        cost: {
          ...webMessage.web!.cost,
          unknown: true,
          includedInReportedTotal: false,
        },
      },
    },
  });
  expect(screen.queryByText('~$0.0100 estimated (partial)')).toBeNull();
  await userEvent.setup().click(screen.getByRole('button', { name: 'Request details' }));
  expect(screen.getByText('~$0.0100 estimated (partial)')).toBeTruthy();
  expect(screen.getByText(/some model or web charges are unknown/)).toBeTruthy();
});

test('web estimates retain the nested OpenAI model pricing provenance in Request details', async () => {
  render(ChatMessage, {
    message: {
      ...webMessage,
      costSource: 'local-estimate',
      reportedCostUsd: null,
      estimatedCostUsd: 0.0142,
      pricingSnapshot: {
        model: {
          provenance: {
            kind: 'openai-documentation',
            confidence: 'documented',
            verifiedAt: '2026-10-04',
          },
        },
      },
    },
  });
  await userEvent.setup().click(screen.getByRole('button', { name: 'Request details' }));
  expect(screen.getByText('~$0.0142 estimated').title).toContain(
    'official OpenAI pricing verified 2026-10-04',
  );
});
