import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { tick } from 'svelte';
import Composer from '../src/components/Composer.svelte';
import MessageTimeline from '../src/components/MessageTimeline.svelte';
import CommandPalette from '../src/components/CommandPalette.svelte';
import AttachmentCard from '../src/components/AttachmentCard.svelte';
import { api } from '../src/lib/api';
import { webMessage, webModel } from './web-fixtures';
vi.mock('../src/lib/api', () => ({
  api: { attachmentPreview: vi.fn(), attachmentImage: vi.fn() },
  errorText: String,
}));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
beforeEach(() => {
  vi.resetAllMocks();
  URL.createObjectURL = vi.fn(() => 'blob:fixture');
  URL.revokeObjectURL = vi.fn();
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  Reflect.deleteProperty(navigator, 'pdfViewerEnabled');
});
function composer(patch: Record<string, unknown> = {}) {
  const onChange = vi.fn(),
    onSend = vi.fn(),
    onStop = vi.fn(),
    onError = vi.fn();
  return {
    ...render(Composer, {
      conversationId: 'a',
      value: '',
      attachments: [],
      onChange,
      onSend,
      onStop,
      onError,
      ...patch,
    }),
    onChange,
    onSend,
    onStop,
    onError,
  };
}
test('composer grows and shrinks for input, restored draft and text size', async () => {
  let height = 44;
  const view = composer();
  const input = screen.getByRole('textbox', { name: 'Message' }) as HTMLTextAreaElement;
  Object.defineProperty(input, 'scrollHeight', { get: () => height });
  const style = vi
    .spyOn(window, 'getComputedStyle')
    .mockReturnValue({ maxHeight: '240px' } as CSSStyleDeclaration);
  height = 160;
  await fireEvent.input(input, { target: { value: 'several\nlines' } });
  await tick();
  expect(input.style.height).toBe('160px');
  height = 500;
  await fireEvent.input(input, { target: { value: 'long' } });
  await tick();
  expect(input.style.height).toBe('240px');
  expect(input.style.overflowY).toBe('auto');
  height = 44;
  await fireEvent.input(input, { target: { value: '' } });
  await tick();
  expect(input.style.height).toBe('44px');
  height = 110;
  await view.rerender({ value: 'restored\ndraft', conversationId: 'b', textSize: 'large' });
  await tick();
  expect(input.style.height).toBe('110px');
  style.mockRestore();
});
test('generation allows drafting and attachment selection, blocks sending, exposes Stop', async () => {
  const u = userEvent.setup();
  const view = composer({ phase: 'generating' });
  const input = screen.getByRole('textbox', { name: 'Message' });
  expect(input).toHaveProperty('disabled', false);
  await u.type(input, 'Next thought{Enter}');
  expect(view.onSend).not.toHaveBeenCalled();
  expect(view.onChange).toHaveBeenLastCalledWith('Next thought', []);
  expect(screen.getByLabelText('Choose attachments')).toHaveProperty('disabled', false);
  await u.click(screen.getByRole('button', { name: 'Stop', exact: true }));
  expect(view.onStop).toHaveBeenCalledOnce();
  await view.rerender({ phase: 'finalising' });
  expect(screen.getByRole('button', { name: 'Send', exact: true })).toHaveProperty(
    'disabled',
    true,
  );
});
test('generation cancellation is available during preparation; IME Enter and Shift+Enter do not send', async () => {
  const view = composer({ phase: 'preparing_attachments', value: 'draft' });
  expect(screen.getByRole('status').textContent).toContain('Preparing attachments');
  await userEvent.setup().click(screen.getByRole('button', { name: 'Stop', exact: true }));
  expect(view.onStop).toHaveBeenCalledOnce();
  await view.rerender({ phase: 'sending' });
  expect(screen.getByRole('button', { name: 'Stop', exact: true })).toBeTruthy();
  await view.rerender({ phase: 'idle' });
  const input = screen.getByRole('textbox', { name: 'Message' });
  await fireEvent.keyDown(input, { key: 'Enter', isComposing: true });
  await fireEvent.keyDown(input, { key: 'Enter', shiftKey: true });
  await fireEvent.compositionStart(input);
  await fireEvent.keyDown(input, { key: 'Enter' });
  expect(view.onSend).not.toHaveBeenCalled();
  await fireEvent.compositionEnd(input);
  await fireEvent.keyDown(input, { key: 'Enter' });
  expect(view.onSend).toHaveBeenCalledOnce();
});
test('drag/drop and clipboard image paste share validation and do not ingest files', async () => {
  const view = composer();
  const region = screen.getByRole('group', { name: 'Message composer' });
  const file = new File(['notes'], 'notes.md', { type: 'text/markdown' });
  await fireEvent.drop(region, { dataTransfer: { files: [file], types: ['Files'] } });
  expect(view.onChange.mock.lastCall?.[1][0].file.name).toBe('notes.md');
  await fireEvent.drop(region, {
    dataTransfer: { files: [new File(['exe'], 'bad.exe')], types: ['Files'] },
  });
  expect(view.onError.mock.lastCall?.[0]).toContain('unsupported');
  const image = new File(['png'], 'image.png', { type: 'image/png' });
  await fireEvent.paste(screen.getByRole('textbox'), {
    clipboardData: { items: [{ kind: 'file', type: 'image/png', getAsFile: () => image }] },
  });
  expect(view.onChange.mock.lastCall?.[1][1].file.name).toMatch(/^Screenshot-.*\.png$/);
  expect(URL.createObjectURL).toHaveBeenCalledOnce();
});
test.each([true, false])(
  'Jump to latest respects reduced motion=%s and deliberate scroll',
  async (reduced) => {
    vi.stubGlobal(
      'matchMedia',
      vi.fn(() => ({ matches: reduced })),
    );
    const view = render(MessageTimeline, {
      messages: [webMessage],
      models: [webModel],
      conversationId: 'a',
      onBranch: vi.fn(),
      onRetry: vi.fn(),
    });
    await tick();
    const scroll = document.querySelector('.chat-scroll') as HTMLDivElement;
    Object.defineProperty(scroll, 'scrollHeight', { value: 2000, configurable: true });
    Object.defineProperty(scroll, 'clientHeight', { value: 400 });
    scroll.scrollTop = 200;
    scroll.scrollTo = vi.fn();
    await fireEvent.scroll(scroll);
    await view.rerender({ messages: [webMessage, { ...webMessage, id: 'next' }] });
    await tick();
    expect(scroll.scrollTop).toBe(200);
    await fireEvent.click(screen.getByRole('button', { name: 'Jump to latest' }));
    expect(scroll.scrollTo).toHaveBeenCalledWith({
      top: 2000,
      behavior: reduced ? 'instant' : 'smooth',
    });
    expect(screen.queryByRole('button', { name: 'Jump to latest' })).toBeNull();
  },
);
test('date separators appear only at local calendar boundaries', () => {
  const first = new Date(2026, 9, 7, 23, 59).toISOString(),
    second = new Date(2026, 9, 8, 0, 1).toISOString();
  render(MessageTimeline, {
    messages: [
      { ...webMessage, id: 'one', createdAt: first },
      { ...webMessage, id: 'two', createdAt: second },
      { ...webMessage, id: 'three', createdAt: second },
    ],
    models: [],
    conversationId: 'a',
    onBranch: vi.fn(),
    onRetry: vi.fn(),
  });
  expect(document.querySelectorAll('.date-separator')).toHaveLength(2);
});
test('command palette keyboard execution and Escape restore focus', async () => {
  const u = userEvent.setup();
  const trigger = document.createElement('button');
  document.body.append(trigger);
  trigger.focus();
  const onExecute = vi.fn(),
    onClose = vi.fn();
  const view = render(CommandPalette, {
    onExecute,
    onClose,
    chatAvailable: true,
    webAvailable: true,
  });
  await waitFor(() =>
    expect(document.activeElement).toBe(screen.getByRole('combobox', { name: 'Search commands' })),
  );
  await u.type(screen.getByRole('combobox'), 'Focus composer{Enter}');
  await tick();
  expect(onClose).toHaveBeenCalledOnce();
  expect(onExecute).toHaveBeenCalledWith('composer');
  await u.keyboard('{Escape}');
  expect(onClose).toHaveBeenCalledTimes(2);
  view.unmount();
  expect(document.activeElement).toBe(trigger);
  trigger.remove();
});
test('text preview is contextual, sanitised and has a raw alternative', async () => {
  vi.mocked(api.attachmentPreview).mockResolvedValue('# Notes\n<script>bad()</script>');
  render(AttachmentCard, {
    attachment: {
      id: 'f',
      originalName: 'notes.md',
      mimeType: 'text/markdown',
      kind: 'text',
      sizeBytes: 4,
      sha256: 'hash',
      createdAt: '2026-10-07',
    },
  });
  expect(api.attachmentPreview).not.toHaveBeenCalled();
  await userEvent.setup().click(screen.getByRole('button', { name: 'Preview notes.md' }));
  expect(await screen.findByRole('heading', { name: 'Notes' })).toBeTruthy();
  expect(document.querySelector('script')).toBeNull();
  await userEvent.setup().click(screen.getByRole('button', { name: 'Raw text' }));
  expect(document.querySelector('.raw-preview')?.textContent).toContain('<script>');
});

test('known text-file language is highlighted literally and never interpreted as HTML', async () => {
  vi.mocked(api.attachmentPreview).mockResolvedValue('print("<script>literal</script>")');
  render(AttachmentCard, {
    attachment: {
      id: 'f',
      originalName: 'analysis.py.txt',
      mimeType: 'text/plain',
      kind: 'text',
      sizeBytes: 4,
      sha256: 'hash',
      createdAt: '2026-10-07',
    },
  });
  await userEvent.setup().click(screen.getByRole('button', { name: 'Preview analysis.py.txt' }));
  expect(await screen.findByRole('button', { name: 'Copy code block' })).toBeTruthy();
  expect(document.querySelector('.hljs-built_in')).toBeTruthy();
  expect(document.querySelector('code')?.textContent).toBe('print("<script>literal</script>")');
  expect(document.querySelector('script')).toBeNull();
});

test('image preview loads full size on demand and restores trigger focus', async () => {
  vi.mocked(api.attachmentImage).mockImplementation(async (_id, thumbnail) =>
    thumbnail === false ? 'data:image/png;base64,full' : 'data:image/png;base64,thumb',
  );
  const view = render(AttachmentCard, {
    attachment: {
      id: 'f',
      originalName: 'plot.png',
      mimeType: 'image/png',
      kind: 'image',
      sizeBytes: 4,
      sha256: 'hash',
      createdAt: '2026-10-07',
    },
  });
  const button = screen.getByRole('button', { name: 'Preview plot.png' });
  await userEvent.setup().click(button);
  await waitFor(() =>
    expect(document.querySelector('.attachment-full-preview')?.getAttribute('src')).toBe(
      'data:image/png;base64,full',
    ),
  );
  expect(api.attachmentImage).toHaveBeenCalledWith('f', false);
  await userEvent.setup().click(screen.getByRole('button', { name: 'Close', exact: true }));
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(document.activeElement).toBe(button);
  view.unmount();
});

test('PDF preview revokes its URL on close; read failures stay in the preview', async () => {
  Object.defineProperty(navigator, 'pdfViewerEnabled', { value: true, configurable: true });
  vi.mocked(api.attachmentPreview).mockResolvedValue(btoa('%PDF fixture'));
  const u = userEvent.setup();
  const view = render(AttachmentCard, {
    attachment: {
      id: 'f',
      originalName: 'paper.pdf',
      mimeType: 'application/pdf',
      kind: 'pdf',
      sizeBytes: 4,
      sha256: 'hash',
      createdAt: '2026-10-07',
    },
  });
  const trigger = screen.getByRole('button', { name: 'Preview paper.pdf' });
  await u.click(trigger);
  await waitFor(() =>
    expect(screen.getByTitle('PDF preview: paper.pdf').getAttribute('src')).toBe('blob:fixture'),
  );
  await u.click(screen.getByRole('button', { name: 'Close', exact: true }));
  // The standalone component owns its open prop; its close callback unmounts Dialog.
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:fixture');
  expect(document.activeElement).toBe(trigger);
  vi.mocked(api.attachmentPreview).mockRejectedValue(new Error('File unavailable'));
  await u.click(trigger);
  expect(await screen.findByRole('alert')).toHaveProperty('textContent', 'Error: File unavailable');
  expect(screen.queryByTitle('PDF preview: paper.pdf')).toBeNull();
  view.unmount();
});

test('PDF preview explains missing platform support without loading bytes', async () => {
  Object.defineProperty(navigator, 'pdfViewerEnabled', { value: false, configurable: true });
  render(AttachmentCard, {
    attachment: {
      id: 'f',
      originalName: 'paper.pdf',
      mimeType: 'application/pdf',
      kind: 'pdf',
      sizeBytes: 4,
      sha256: 'hash',
      createdAt: '2026-10-07',
    },
  });
  await userEvent.setup().click(screen.getByRole('button', { name: 'Preview paper.pdf' }));
  expect(await screen.findByText('PDF preview is unavailable on this device.')).toBeTruthy();
  expect(api.attachmentPreview).not.toHaveBeenCalled();
  expect(screen.queryByTitle('PDF preview: paper.pdf')).toBeNull();
});
