import { tick } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, within, waitFor, fireEvent } from '@testing-library/svelte';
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
  vi.mocked(api.search).mockImplementation(async (query, archived) =>
    conversations
      .filter((c) => c.archived === archived && c.title.toLowerCase().includes(query.toLowerCase()))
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
    onConversationAction: vi.fn(),
    onSettings: vi.fn(),
    onUsage: vi.fn(),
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
  expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Usage', exact: true }));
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
  expect(screen.getAllByRole('button', { name: /^Shared research/ })).toHaveLength(1);

  await user.click(screen.getByRole('button', { name: 'Expand assistant Statistics' }));
  expect(
    screen
      .getByRole('button', { name: 'Collapse assistant Statistics' })
      .getAttribute('aria-expanded'),
  ).toBe('true');
  expect(screen.getAllByRole('button', { name: /^Shared research/ })).toHaveLength(2);
  await user.click(screen.getByRole('button', { name: 'New conversation with Statistics' }));
  expect(actions.onNewAssistantChat).toHaveBeenCalledExactlyOnceWith('assistant-1');

  await user.click(screen.getByRole('button', { name: 'Expand folder University' }));
  const references = screen.getAllByRole('button', { name: /^Shared research/ });
  expect(references).toHaveLength(3);
  expect(references.every((row) => row.getAttribute('aria-current') === 'page')).toBe(true);
  await user.click(references[1]);
  await user.click(references[2]);
  expect(actions.onSelectConversation).toHaveBeenNthCalledWith(1, 'shared');
  expect(actions.onSelectConversation).toHaveBeenNthCalledWith(2, 'shared');
  await user.click(screen.getByRole('button', { name: 'Collapse assistant Statistics' }));
  await user.click(screen.getByRole('button', { name: 'Collapse folder University' }));
  expect(screen.getAllByRole('button', { name: /^Shared research/ })).toHaveLength(1);
});

test.each([false, true])(
  'Recents Show more expands in place and preserves selection (drawer=%s)',
  async (drawerOpen) => {
    const user = userEvent.setup();
    const actions = showSidebar('recent-0', drawerOpen);
    const extra = Array.from({ length: 14 }, (_, index) =>
      conversation(`recent-${index}`, `Recent ${index}`, index),
    );
    await actions.view.rerender({ conversations: extra });
    const recents = within(document.getElementById('recent-nav')!);
    expect(recents.getAllByRole('button', { name: /^Recent/ })).toHaveLength(5);
    await user.click(recents.getByRole('button', { name: 'Show more' }));
    expect(recents.getAllByRole('button', { name: /^Recent/ })).toHaveLength(10);
    await user.click(recents.getByRole('button', { name: 'Show more' }));
    expect(recents.getAllByRole('button', { name: /^Recent/ })).toHaveLength(14);
    expect(recents.queryByRole('button', { name: 'Show more' })).toBeNull();
    expect(screen.queryByRole('heading', { name: 'All conversations' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Back to navigation' })).toBeNull();
    expect(screen.queryByLabelText('Conversation status')).toBeNull();
    expect(screen.getByRole('button', { name: 'New chat' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Expand assistant Statistics' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Expand folder University' })).toBeTruthy();
    expect(
      screen.getByRole('button', { name: 'Recent 0', exact: true }).getAttribute('aria-current'),
    ).toBe('page');
    expect(document.querySelectorAll('#recent-nav small')).toHaveLength(0);
    expect(actions.onSelectConversation).not.toHaveBeenCalled();
    expect(actions.onClose).not.toHaveBeenCalled();
    expect(document.querySelectorAll('aside')).toHaveLength(1);
  },
);

test('secondary history, search and archive use the same sidebar with quiet initial focus', async () => {
  const user = userEvent.setup();
  const actions = showSidebar('recent-0');
  expect(screen.getByRole('button', { name: /^Important work/ })).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Archived conversations' })).toBeNull();
  await user.click(screen.getByRole('button', { name: 'Usage', exact: true }));
  expect(actions.onUsage).toHaveBeenCalledOnce();
  await actions.view.component.openHistory();
  expect(document.activeElement).toBe(screen.getByRole('heading', { name: 'All conversations' }));
  expect(screen.getByRole('button', { name: /^Recent 5/ })).toBeTruthy();
  await user.keyboard('{Escape}');
  expect(screen.getByRole('button', { name: 'New chat' })).toBeTruthy();
  await actions.view.component.openHistory();
  await user.click(screen.getByRole('button', { name: 'Search conversations' }));
  await user.type(screen.getByRole('textbox', { name: 'Search conversations' }), 'Shared');
  expect(await screen.findByRole('button', { name: /^Shared research/ })).toBeTruthy();
  expect(screen.queryByRole('button', { name: /^Recent 5/ })).toBeNull();
  await user.click(screen.getByRole('button', { name: /^Shared research/ }));
  expect(actions.onSelectConversation).toHaveBeenCalledWith('shared', null);
  await user.keyboard('{Escape}');
  expect(screen.getByRole('heading', { name: 'All conversations' })).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Back to navigation' }));
  expect(screen.getByRole('button', { name: 'New chat' })).toBeTruthy();
  await actions.view.component.openHistory(true);
  expect(screen.getByRole('button', { name: /^Old notes/ })).toBeTruthy();
  expect(screen.queryByRole('button', { name: /^Recent 0/ })).toBeNull();
  expect(screen.getByRole('combobox', { name: 'Conversation status' }).textContent).toContain(
    'Archived chats',
  );
  await user.click(screen.getByRole('button', { name: 'Search conversations' }));
  await user.type(screen.getByRole('textbox', { name: 'Search conversations' }), 'Old');
  await screen.findByRole('button', { name: /^Old notes/ });
  expect(api.search).toHaveBeenLastCalledWith('Old', true, 50);
});

test('an inert drawer leaves Escape and focus trapping to the overlaid modal', async () => {
  vi.stubGlobal(
    'matchMedia',
    vi.fn(() => ({ matches: true })),
  );
  const { onClose } = showSidebar('shared', true);
  const navigation = screen.getByLabelText('Navigation');
  const shell = navigation.parentElement!;
  shell.setAttribute('inert', '');
  await fireEvent.keyDown(window, { key: 'Escape' });
  expect(onClose).not.toHaveBeenCalled();
  shell.removeAttribute('inert');
  await fireEvent.keyDown(window, { key: 'Escape' });
  expect(onClose).toHaveBeenCalledOnce();
});

test('mobile drawer uses the same navigation controls and selection callback', async () => {
  const user = userEvent.setup();
  const actions = showSidebar(null, true);
  const drawer = screen.getByLabelText('Navigation');
  expect(drawer.classList.contains('mobile-open')).toBe(true);
  expect(document.querySelectorAll('aside')).toHaveLength(1);
  await user.click(screen.getByRole('button', { name: 'Expand assistant Statistics' }));
  await user.click(screen.getAllByRole('button', { name: /^Shared research/ })[1]);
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

test('home and history rows are title-first, custom assistant identity is inline and empty sections retain creation', async () => {
  const user = userEvent.setup();
  const { view } = showSidebar();
  expect(
    screen.getByRole('button', { name: 'Shared research', exact: true }).querySelector('small'),
  ).toBeNull();
  expect(
    screen.getByRole('button', { name: 'Important work', exact: true }).querySelector('small'),
  ).toBeNull();
  await view.component.openHistory();
  expect(
    screen.getByRole('button', { name: /^Shared research/ }).querySelector('small')?.textContent,
  ).toContain('Statistics');
  expect(
    screen.getByRole('button', { name: 'Recent 0', exact: true }).querySelector('small'),
  ).toBeNull();
  expect(document.body.textContent).not.toContain('Ordinary chat');
  expect(screen.getByRole('heading', { name: 'Older' })).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Back to navigation' }));
  await view.rerender({ assistants: [], folders: [], conversations: [] });
  expect(screen.queryByText('No folders yet.')).toBeNull();
  expect(screen.queryByText('No custom assistants yet.')).toBeNull();
  expect(screen.queryByRole('heading', { name: 'Folders' })).toBeNull();
  expect(screen.queryByRole('heading', { name: 'Assistants' })).toBeNull();
  expect(screen.queryByRole('button', { name: 'New folder', exact: true })).toBeNull();
  expect(screen.queryByRole('button', { name: 'New assistant', exact: true })).toBeNull();
  await user.click(screen.getByRole('button', { name: 'Add', exact: true }));
  expect(screen.getByRole('menuitem', { name: 'New folder', exact: true })).toBeTruthy();
  expect(screen.getByRole('menuitem', { name: 'New assistant', exact: true })).toBeTruthy();
});

test('sidebar row overflow is reachable by Tab and Enter, retains selection and dispatches actions without opening the chat', async () => {
  const user = userEvent.setup();
  const actions = showSidebar();
  const row = screen.getByRole('button', { name: 'Shared research', exact: true });
  row.focus();
  await user.tab();
  const trigger = screen.getByRole('button', { name: 'Actions for Shared research' });
  expect(document.activeElement).toBe(trigger);
  await user.keyboard('{Enter}');
  expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: 'Rename' }));
  await fireEvent.scroll(document.querySelector('.nav-scroll')!);
  expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: 'Rename' }));
  expect(screen.getByRole('menuitem', { name: 'Move to folder…' })).toBeTruthy();
  await user.keyboard('{ArrowDown}{Enter}');
  expect(actions.onConversationAction).toHaveBeenCalledExactlyOnceWith('pin', conversations[0]);
  expect(actions.onSelectConversation).not.toHaveBeenCalled();
  expect(row.getAttribute('aria-current')).toBe('page');
  expect(document.activeElement).toBe(trigger);
  expect(screen.queryByRole('menu')).toBeNull();
  await user.keyboard('{ArrowDown}{Escape}');
  expect(screen.queryByRole('menu')).toBeNull();
  expect(screen.getByRole('button', { name: 'New chat' })).toBeTruthy();
  await actions.view.component.openHistory(true);
  await user.click(screen.getByRole('button', { name: 'Actions for Old notes' }));
  await user.click(screen.getByRole('menuitem', { name: 'Restore' }));
  expect(actions.onConversationAction).toHaveBeenLastCalledWith('archive', conversations.at(-1));
});

test('a sole Personal assistant stays compact while creation, editing and history remain available', async () => {
  const user = userEvent.setup();
  const actions = showSidebar();
  const personal = { ...assistant, name: 'Personal' };
  await actions.view.rerender({ assistants: [personal], folders: [] });
  expect(screen.queryByRole('heading', { name: 'Assistants' })).toBeNull();
  expect(screen.queryByRole('heading', { name: 'Folders' })).toBeNull();
  await user.click(screen.getByRole('button', { name: 'New conversation with Personal' }));
  expect(actions.onNewAssistantChat).toHaveBeenCalledExactlyOnceWith(personal.id);
  await user.click(screen.getByRole('button', { name: 'Edit assistant Personal' }));
  expect(actions.onEditAssistant).toHaveBeenCalledExactlyOnceWith(personal);
  await user.click(screen.getByRole('button', { name: 'Add', exact: true }));
  expect(screen.getAllByRole('menuitem')).toHaveLength(2);
  await user.click(screen.getByRole('menuitem', { name: 'New assistant' }));
  expect(actions.onNewAssistant).toHaveBeenCalledOnce();
  await user.click(screen.getByRole('button', { name: 'Add', exact: true }));
  await user.click(screen.getByRole('menuitem', { name: 'New folder' }));
  expect(actions.onNewFolder).toHaveBeenCalledOnce();
  await actions.view.component.openHistory();
  expect(
    screen.getByRole('button', { name: 'Shared research', exact: true }).querySelector('small'),
  ).toBeNull();
});

test.each([false, true])(
  'pending conversations are absent from every navigation projection (pinned=%s)',
  async (pinned) => {
    const user = userEvent.setup();
    const actions = showSidebar('pending:draft');
    const pending = conversation('pending:draft', 'Unsent workspace', 0, {
      assistantId: assistant.id,
      folderId: folder.id,
      pinned,
    });
    await actions.view.rerender({ conversations: [pending, ...conversations] });
    expect(document.querySelector('[data-conversation-id="pending:draft"]')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Expand assistant Statistics' }));
    await user.click(screen.getByRole('button', { name: 'Expand folder University' }));
    expect(screen.queryByText('Unsent workspace')).toBeNull();
    await actions.view.component.openHistory();
    expect(screen.queryByText('Unsent workspace')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Search conversations', exact: true }));
    vi.mocked(api.search).mockResolvedValueOnce([
      {
        conversationId: pending.id,
        messageId: null,
        title: pending.title,
        snippet: pending.title,
        category: 'metadata',
        createdAt: pending.updatedAt,
      },
    ]);
    await user.type(screen.getByRole('textbox', { name: 'Search conversations' }), 'Unsent');
    await waitFor(() => expect(api.search).toHaveBeenCalledWith('Unsent', false, 50));
    await waitFor(() => expect(screen.queryByText('Searching…')).toBeNull());
    expect(screen.queryByText('Unsent workspace')).toBeNull();
    expect(actions.onSelectConversation).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Back to navigation' }));
    await user.click(screen.getByRole('button', { name: 'Back to navigation' }));
    const saved = { ...pending, id: 'saved' };
    await actions.view.rerender({
      conversations: [saved, ...conversations],
      selectedConversationId: 'saved',
    });
    // Recents/Pinned plus both expanded container lists now reference the saved identity.
    expect(screen.getAllByRole('button', { name: saved.title, exact: true })).toHaveLength(3);
    expect(
      screen
        .getAllByRole('button', { name: saved.title, exact: true })
        .every((el) => el.getAttribute('aria-current') === 'page'),
    ).toBe(true);
    await actions.view.component.openHistory();
    await user.click(screen.getByRole('button', { name: /^Unsent workspace/ }));
    expect(actions.onSelectConversation).toHaveBeenCalledWith('saved');
  },
);

test.each([
  { assistants: [{ ...assistant, name: 'Personal' }], folders: [], generic: true },
  { assistants: [assistant, { ...assistant, id: 'second' }], folders: [], generic: true },
  { assistants: [{ ...assistant, name: 'Personal' }], folders: [folder], generic: true },
  { assistants: [assistant, { ...assistant, id: 'second' }], folders: [folder], generic: false },
])('creation actions are unique across sparse and populated sections: $generic', async (state) => {
  const user = userEvent.setup();
  const actions = showSidebar();
  await actions.view.rerender({ assistants: state.assistants, folders: state.folders });
  if (state.generic) {
    expect(screen.queryByRole('button', { name: 'New assistant', exact: true })).toBeNull();
    expect(screen.queryByRole('button', { name: 'New folder', exact: true })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Add', exact: true }));
    expect(screen.getAllByRole('menuitem').map((item) => item.textContent)).toEqual([
      'New assistant',
      'New folder',
    ]);
  } else {
    expect(screen.queryByRole('button', { name: 'Add', exact: true })).toBeNull();
    expect(screen.getAllByRole('button', { name: 'New assistant', exact: true })).toHaveLength(1);
    expect(screen.getAllByRole('button', { name: 'New folder', exact: true })).toHaveLength(1);
  }
});

test('Add menu supports keyboard opening, movement, selection, dismissal and normal Tab order', async () => {
  const user = userEvent.setup();
  const actions = showSidebar();
  await actions.view.rerender({ assistants: [{ ...assistant, name: 'Personal' }], folders: [] });
  const trigger = screen.getByRole('button', { name: 'Add', exact: true });
  trigger.focus();
  await user.keyboard('{Enter}');
  expect(trigger.getAttribute('aria-controls')).toBe(screen.getByRole('menu').id);
  expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: 'New assistant' }));
  await user.keyboard('{End}{Home}{ArrowDown}{Enter}');
  expect(actions.onNewFolder).toHaveBeenCalledOnce();
  expect(document.activeElement).toBe(trigger);
  await user.keyboard('{ArrowUp}{ArrowDown}');
  expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: 'New assistant' }));
  await user.keyboard('{Escape}');
  expect(screen.queryByRole('menu')).toBeNull();
  expect(document.activeElement).toBe(trigger);
  expect(actions.onClose).not.toHaveBeenCalled();
  await user.keyboard(' ');
  await user.tab();
  expect(screen.queryByRole('menu')).toBeNull();
  expect(document.activeElement).toBe(
    screen.getByRole('button', { name: 'Important work', exact: true }),
  );
  await user.click(trigger);
  await user.click(document.body);
  expect(screen.queryByRole('menu')).toBeNull();
});
