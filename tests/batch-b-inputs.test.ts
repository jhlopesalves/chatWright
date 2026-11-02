import { afterEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { attachmentAccept, compatibilityError, selectAttachments } from '../src/lib/attachments';
import AttachmentPicker from '../src/components/AttachmentPicker.svelte';
import AttachmentCard from '../src/components/AttachmentCard.svelte';
import ChatMessage from '../src/components/ChatMessage.svelte';
import { webMessage, webModel } from './web-fixtures';
import { api } from '../src/lib/api';
import type { Attachment } from '../src/lib/types';
vi.mock('../src/lib/api', () => ({
  api: { attachmentPreview: vi.fn(), attachmentImage: vi.fn() },
  errorText: String,
}));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});
const user = () => userEvent.setup({ applyAccept: false });
const office: Attachment = {
  id: 'office',
  originalName: 'survey.xlsx',
  kind: 'spreadsheet',
  mimeType: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
  sizeBytes: 512,
  sha256: 'fixture',
  createdAt: '2026-11-01',
};
test.each(
  'csv tsv json jsonl ndjson yaml yml toml xml html htm css js mjs cjs jsx ts tsx py pyw r sql rs sh bash zsh c h cc cpp hpp java kt go'.split(
    ' ',
  ),
)('allow-listed %s accepts generic source MIME and mixed case', (extension) => {
  for (const type of [
    '',
    'application/octet-stream',
    'text/plain',
    'text/x-source',
    'application/json',
  ]) {
    const selected = selectAttachments(
      [],
      [new File(['UTF-8'], `source.${extension.toUpperCase()}`, { type })],
    );
    expect(selected[0].kind).toBe('text');
  }
  expect(attachmentAccept.split(',')).toContain(`.${extension}`);
});
test('unknown extensions remain rejected even with a text MIME; binaries retain MIME checks', () => {
  for (const name of [
    'unknown.zzz',
    'script.exe',
    'legacy.doc',
    'legacy.ppt',
    'macro.docm',
    'macro.xlsm',
    'macro.pptm',
  ])
    expect(() =>
      selectAttachments([], [new File(['UTF-8'], name, { type: 'text/plain' })]),
    ).toThrow('unsupported');
  expect(() =>
    selectAttachments([], [new File(['x'], 'fake.png', { type: 'text/plain' })]),
  ).toThrow('unsupported');
  expect(() =>
    selectAttachments([], [new File(['x'], 'fake.pdf', { type: 'text/plain' })]),
  ).toThrow('unsupported');
});
test('Office picker labels semantic kinds and needs no native file capability', async () => {
  const onChange = vi.fn();
  const view = render(AttachmentPicker, { onChange, onError: vi.fn() });
  await user().upload(
    screen.getByLabelText('Choose attachments'),
    ['a.docx', 'b.xlsx', 'c.xls', 'd.pptx'].map((name) => new File(['binary'], name)),
  );
  const attachments = onChange.mock.calls[0][0];
  expect(attachments.map((a: { kind: string }) => a.kind)).toEqual([
    'document',
    'spreadsheet',
    'spreadsheet',
    'presentation',
  ]);
  await view.rerender({ attachments });
  expect(screen.getByText(/Document ·/)).toBeTruthy();
  expect(screen.getAllByText(/Spreadsheet ·/)).toHaveLength(2);
  expect(screen.getByText(/Presentation ·/)).toBeTruthy();
  expect(
    compatibilityError(
      undefined,
      attachments.map((a: { kind: Attachment['kind']; file: File }) => ({
        kind: a.kind,
        originalName: a.file.name,
      })),
      'openai',
    ),
  ).toBe('');
});
test('Office preview loads persisted extraction as inert text and explicitly labels a shortened preview', async () => {
  vi.mocked(api.attachmentPreview).mockResolvedValue(
    '# Workbook: survey.xlsx\n<script>never_execute()</script>\n' + 'x'.repeat(70_000),
  );
  render(AttachmentCard, { attachment: office });
  await user().click(screen.getByRole('button', { name: 'Preview survey.xlsx' }));
  expect(await screen.findByText(/Preview shortened/)).toBeTruthy();
  expect(api.attachmentPreview).toHaveBeenCalledWith('office');
  expect(api.attachmentImage).not.toHaveBeenCalled();
  await user().click(screen.getByRole('button', { name: 'Raw text', exact: true }));
  expect(document.querySelector('.raw-preview')!.textContent).toContain('<script>never_execute()');
  expect(document.querySelector('.raw-preview')!.textContent!.length).toBe(65_536);
  expect(document.querySelector('script')).toBeNull();
});
test('tool provenance appears only within Request details, with collapsible inert JSON', async () => {
  const message = {
    ...webMessage,
    content: 'Visible final answer',
    web: null,
    toolRuns: [
      {
        id: 'run',
        callId: 'call',
        toolName: 'test_echo',
        arguments: { text: '<script>payload</script>' },
        result: { echo: '<script>payload</script>' },
        status: 'complete' as const,
        sequence: 0,
        providerRequestId: 'tool-request',
        startedAt: '2026-11-01',
        finishedAt: '2026-11-01',
        error: null,
      },
    ],
  };
  render(ChatMessage, { message, models: [webModel] });
  expect(screen.queryByText('test_echo')).toBeNull();
  await user().click(screen.getByRole('button', { name: 'Request details' }));
  const region = screen.getByRole('region', { name: 'Request details' });
  expect(region.querySelector('summary')!.textContent).toContain('test_echo · complete');
  expect(region.querySelector('details')!.open).toBe(false);
  await user().click(region.querySelector('summary')!);
  expect(region.querySelector('details')!.open).toBe(true);
  expect(region.textContent).toContain('<script>payload</script>');
  expect(region.querySelector('script')).toBeNull();
});

test('mixed Web subtotals remain labelled when the reported request total includes Web', async () => {
  const message = {
    ...webMessage,
    web: {
      ...webMessage.web!,
      cost: {
        ...webMessage.web!.cost,
        reportedCostUsd: 0.005,
        estimatedCostUsd: 0.007,
        includedInReportedTotal: true,
        unknown: true,
        costSource: 'mixed-accounted' as const,
      },
    },
  };
  render(ChatMessage, { message, models: [webModel] });
  await user().click(screen.getByRole('button', { name: 'Request details' }));
  expect(screen.getByText(/Web cost:.*reported \(known subtotal\)/)).toBeTruthy();
  expect(screen.getByText(/Web cost:.*estimated \(known subtotal\)/)).toBeTruthy();
});
