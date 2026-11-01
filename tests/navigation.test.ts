import { tick } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, within, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { api } from '../src/lib/api';
vi.mock('../src/lib/api', () => ({ api: { search: vi.fn() }, errorText: String }));
import NavigationSidebar from '../src/components/NavigationSidebar.svelte';
import type { Assistant, Conversation, Folder } from '../src/lib/types';

const assistant: Assistant = {
  id: 'assistant-1',
  name: 'Statistics',
  description: '',
  avatar: '',
  instructions: 'Explain statistical assumptions.',
  providerId: 'openrouter',
  modelId: 'model-1',
  generationSettings: { temperature: 0.3 },
  createdAt: '2026-09-01T00:00:00Z',
  updatedAt: '2026-09-01T00:00:00Z',
};
const folder: Folder = { id: 'folder-1', name: 'University', createdAt: '2026-09-01T00:00:00Z' };
function conversation(
  id: string,
  title: string,
  daysAgo: number,
  patch: Partial<Conversation> = {},
): Conversation {
  return {
    id,
    title,
    assistantId: null,
    folderId: null,
    pinned: false,
    archived: false,
    providerId: 'openrouter',
    modelId: 'model-1',
    generationSettings: {},
    createdAt: `2026-09-${String(20 - daysAgo).padStart(2, '0')}T00:00:00Z`,
    updatedAt: `2026-09-${String(20 - daysAgo).padStart(2, '0')}T00:00:00Z`,
    ...patch,
  };
}
const conversations = [
  conversation('shared', 'Shared research', 0, { assistantId: assistant.id, folderId: folder.id }),
  ...Array.from({ length: 6 }, (_, index) =>
    conversation(`recent-${index}`, `Recent ${index}`, index + 1),
  ),
  conversation('pinned', 'Important work', 8, { pinned: true }),
  conversation('archived', 'Old notes', 9, { archived: true }),
];

beforeEach(() => {
  localStorage.clear();
  vi.mocked(api.search).mockImplementation(async (query) =>
    conversations
      .filter((c) => c.title.toLowerCase().includes(query.toLowerCase()))
      .map((c) => ({
        conversationId: c.id,
        messageId: null,
        title: c.title,
        snippet: c.title,
        category: 'metadata',
        createdAt: c.updatedAt,
      })),
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function showSidebar(selectedConversationId: string | null = 'shared', drawerOpen = false) {
  const actions = {
    onClose: vi.fn(),
    onNewChat: vi.fn(),
    onNewAssistant: vi.fn(),
    onEditAssistant: vi.fn(),
    onNewAssistantChat: vi.fn(),
    onNewFolder: vi.fn(),
    onFolderAction: vi.fn(),
    onSelectConversation: vi.fn(),
    onUsage: vi.fn(),
    onSettings: vi.fn(),
  };
  const view = render(NavigationSidebar, {
    assistants: [assistant],
    folders: [folder],
    conversations,
    selectedConversationId,
    drawerOpen,
    ...actions,
  });
  return { ...actions, view };
}

test('mobile drawer skips hidden desktop controls, traps focus and restores its opener', async () => {
  vi.stubGlobal(
    'matchMedia',
    vi.fn(() => ({ matches: true })),
  );
  const trigger = document.createElement('button');
  trigger.textContent = 'Open navigation';
  document.body.append(trigger);
  const { view } = showSidebar(null);
  // jsdom does not load responsive CSS; reproduce the hidden desktop control.
  screen.getByRole('button', { name: 'Collapse sidebar' }).style.display = 'none';
  trigger.focus();
  await view.rerender({ drawerOpen: true });
  await tick();
  const first = screen.getByRole('button', { name: 'Search conversations' });
  expect(document.activeElement).toBe(first);
  await userEvent.setup().keyboard('{Shift>}{Tab}{/Shift}');
  expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Settings' }));
  await view.rerender({ drawerOpen: false });
  await tick();
  expect(document.activeElement).toBe(trigger);
  trigger.remove();
});

test('one sidebar expands assistants and folders, preserving conversation identity', async () => {
  const user = userEvent.setup();
  const actions = showSidebar();
  expect(document.querySelectorAll('aside')).toHaveLength(1);
  expect(screen.queryByText('Conversations')).toBeNull();
  expect(screen.getAllByRole('button', { name: /Shared research/ })).toHaveLength(1);

  await user.click(screen.getByRole('button', { name: 'Expand assistant Statistics' }));
  expect(
    screen
      .getByRole('button', { name: 'Collapse assistant Statistics' })
      .getAttribute('aria-expanded'),
  ).toBe('true');
  expect(screen.getAllByRole('button', { name: /Shared research/ })).toHaveLength(2);
  await user.click(screen.getByRole('button', { name: 'New conversation with Statistics' }));
  expect(actions.onNewAssistantChat).toHaveBeenCalledExactlyOnceWith('assistant-1');

  await user.click(screen.getByRole('button', { name: 'Expand folder University' }));
  const references = screen.getAllByRole('button', { name: /Shared research/ });
  expect(references).toHaveLength(3);
  expect(references.every((row) => row.getAttribute('aria-current') === 'page')).toBe(true);
  await user.click(references[1]);
  await user.click(references[2]);
  expect(actions.onSelectConversation).toHaveBeenNthCalledWith(1, 'shared');
  expect(actions.onSelectConversation).toHaveBeenNthCalledWith(2, 'shared');
  await user.click(screen.getByRole('button', { name: 'Collapse assistant Statistics' }));
  await user.click(screen.getByRole('button', { name: 'Collapse folder University' }));
  expect(screen.getAllByRole('button', { name: /Shared research/ })).toHaveLength(1);
});

test('recents, pinned, all conversations, search and archive use the same sidebar', async () => {
  const user = userEvent.setup();
  const actions = showSidebar('recent-0');
  expect(screen.getByRole('button', { name: /Recent 0/ }).getAttribute('aria-current')).toBe(
    'page',
  );
  expect(screen.getByRole('button', { name: /Important work/ })).toBeTruthy();
  expect(screen.queryByRole('button', { name: /Old notes/ })).toBeNull();
  await user.click(screen.getByRole('button', { name: 'Show more' }));
  expect(screen.getByRole('heading', { name: 'All conversations' })).toBeTruthy();
  expect(document.querySelectorAll('aside')).toHaveLength(1);
  expect(screen.getByRole('button', { name: /Recent 5/ })).toBeTruthy();
  await user.keyboard('{Escape}');
  expect(screen.getByRole('button', { name: 'New chat' })).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Show more' }));
  await user.click(screen.getByRole('button', { name: 'Search conversations' }));
  await user.type(screen.getByRole('textbox', { name: 'Search conversations' }), 'Shared');
  expect(await screen.findByRole('button', { name: /Shared research/ })).toBeTruthy();
  expect(screen.queryByRole('button', { name: /Recent 5/ })).toBeNull();
  await user.click(screen.getByRole('button', { name: /Shared research/ }));
  expect(actions.onSelectConversation).toHaveBeenCalledWith('shared', null);
  await user.keyboard('{Escape}');
  expect(screen.getByRole('heading', { name: 'All conversations' })).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Back to navigation' }));
  expect(screen.getByRole('button', { name: 'New chat' })).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Archived conversations' }));
  expect(screen.getByRole('button', { name: /Old notes/ })).toBeTruthy();
  expect(screen.queryByRole('button', { name: /Recent 0/ })).toBeNull();
  expect(
    within(screen.getByRole('group', { name: 'Conversation status' }))
      .getByRole('button', { name: 'Archived' })
      .getAttribute('aria-pressed'),
  ).toBe('true');
});

test('mobile drawer uses the same navigation controls and selection callback', async () => {
  const user = userEvent.setup();
  const actions = showSidebar(null, true);
  const drawer = screen.getByLabelText('Navigation');
  expect(drawer.classList.contains('mobile-open')).toBe(true);
  expect(document.querySelectorAll('aside')).toHaveLength(1);
  await user.click(screen.getByRole('button', { name: 'Expand assistant Statistics' }));
  await user.click(screen.getAllByRole('button', { name: /Shared research/ })[1]);
  expect(actions.onSelectConversation).toHaveBeenCalledWith('shared');
  await user.click(screen.getByRole('button', { name: 'Close navigation' }));
  expect(actions.onClose).toHaveBeenCalledOnce();
});

test('FTS results retain message identity, safe snippets and ignore stale responses', async () => {
  const user = userEvent.setup();
  let finishFirst!: (value: Awaited<ReturnType<typeof api.search>>) => void;
  vi.mocked(api.search)
    .mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finishFirst = resolve;
        }),
    )
    .mockResolvedValueOnce([
      {
        conversationId: 'shared',
        messageId: 'matching-turn',
        title: 'Shared research',
        snippet: 'Matched <script>literal</script> eigenvectors',
        category: 'message',
        createdAt: '2026-10-07',
      },
    ]);
  const actions = showSidebar();
  await user.click(screen.getByRole('button', { name: 'Search conversations', exact: true }));
  const input = screen.getByRole('textbox', { name: 'Search conversations' });
  await user.type(input, 'first');
  await waitFor(() => expect(api.search).toHaveBeenCalledWith('first', false, 50));
  await user.clear(input);
  await user.type(input, 'eigen');
  const result = await screen.findByRole('button', { name: /Matched.*eigenvectors/ });
  expect(document.querySelector('script')).toBeNull();
  finishFirst([
    {
      conversationId: 'old',
      messageId: 'old-turn',
      title: 'Stale answer',
      snippet: 'old',
      category: 'message',
      createdAt: '2026-10-07',
    },
  ]);
  await tick();
  expect(screen.queryByText('Stale answer')).toBeNull();
  await user.click(result);
  expect(actions.onSelectConversation).toHaveBeenCalledWith('shared', 'matching-turn');
});

test('home rows show only titles while history retains metadata and empty sections retain creation', async () => {
  const user = userEvent.setup();
  const { view } = showSidebar();
  expect(
    screen.getByRole('button', { name: 'Shared research', exact: true }).querySelector('small'),
  ).toBeNull();
  expect(
    screen.getByRole('button', { name: 'Important work', exact: true }).querySelector('small'),
  ).toBeNull();
  await user.click(screen.getByRole('button', { name: 'Show more', exact: true }));
  expect(
    screen.getByRole('button', { name: /Shared research/ }).querySelector('small')?.textContent,
  ).toContain('Statistics');
  await user.click(screen.getByRole('button', { name: 'Back to navigation' }));
  await view.rerender({ assistants: [], folders: [], conversations: [] });
  expect(screen.queryByText('No folders yet.')).toBeNull();
  expect(screen.queryByText('No custom assistants yet.')).toBeNull();
  expect(screen.getByRole('button', { name: 'New folder', exact: true })).toBeTruthy();
  expect(screen.getByRole('button', { name: 'New assistant', exact: true })).toBeTruthy();
});
