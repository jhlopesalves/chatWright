<script lang="ts">
  import { onMount, onDestroy, tick } from 'svelte';
  import { api, errorText } from '../lib/api';
  import type { SearchResult } from '../lib/types';
  import Icon from './Icon.svelte';
  import ProductBrand from './ProductBrand.svelte';
  import type { Assistant, Conversation, ConversationAction, Folder } from '../lib/types';
  import { historyDateGroup } from '../lib/dates';
  import { isPersistedConversationId } from '../lib/navigation';
  import Avatar from './Avatar.svelte';
  import ConversationNavItem from './ConversationNavItem.svelte';
  import NavigationAddMenu from './NavigationAddMenu.svelte';
  import Select from './Select.svelte';

  export let assistants: Assistant[];
  export let folders: Folder[];
  export let conversations: Conversation[];
  export let selectedConversationId: string | null;
  export let drawerOpen: boolean;
  export let collapsed = false;
  export let inert = false;
  export let onToggle: () => void = () => {};
  export let onClose: () => void;
  export let onNewChat: () => void;
  export let onNewAssistant: () => void;
  export let onEditAssistant: (assistant: Assistant) => void;
  export let onNewAssistantChat: (assistantId: string) => void;
  export let onNewFolder: () => void;
  export let onFolderAction: (folder: Folder) => void;
  export let onSelectConversation: (id: string, messageId?: string | null) => void;
  export let onConversationAction: (action: ConversationAction, conversation: Conversation) => void;
  export let onSettings: () => void;
  export let onUsage: () => void;
  export let onExploreModels: (() => void) | undefined = undefined;

  type Section = 'assistants' | 'folders' | 'recents';
  type View = 'home' | 'all' | 'search';
  const preferenceKey = 'personal-chat-navigation-v1';
  let view: View = 'home';
  let returnView: 'home' | 'all' = 'home';
  let archived = false;
  let query = '';
  let searchResults: SearchResult[] = [];
  let searchError = '';
  let searching = false;
  let searchRequest = 0;
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  $: scheduleSearch(query, archived, view, listLimit);
  function scheduleSearch(text: string, archive: boolean, currentView: View, limit: number) {
    const request = ++searchRequest;
    if (searchTimer) clearTimeout(searchTimer);
    searching = false;
    searchError = '';
    searchResults = [];
    if (currentView !== 'search' || !text.trim()) return;
    searching = true;
    searchTimer = setTimeout(async () => {
      try {
        const results = await api.search(text, archive, limit);
        if (request === searchRequest)
          searchResults = results.filter((result) =>
            isPersistedConversationId(result.conversationId),
          );
      } catch (e) {
        if (request === searchRequest) searchError = errorText(e);
      } finally {
        if (request === searchRequest) searching = false;
      }
    }, 180);
  }
  onDestroy(() => {
    searchRequest++;
    if (searchTimer) clearTimeout(searchTimer);
  });
  let searchInput: HTMLInputElement;
  let viewHeading: HTMLHeadingElement;
  let homeHeading: HTMLHeadingElement;
  let navigationElement: HTMLElement;
  let expandedSections: Record<Section, boolean> = {
    assistants: true,
    folders: true,
    recents: true,
  };
  let expandedAssistants: string[] = [];
  let expandedFolders: string[] = [];
  let resultLimits: Record<string, number> = {};
  let pinnedLimit = 5;
  let recentLimit = 5;
  let listLimit = 50;

  function indexConversations(items: Conversation[]) {
    // One metadata pass feeds every navigation projection; messages are loaded on selection.
    const active = items
      .filter((conversation) => !conversation.archived)
      .sort((left, right) => right.updatedAt.localeCompare(left.updatedAt));
    const byAssistant = new Map<string, Conversation[]>();
    const byFolder = new Map<string, Conversation[]>();
    for (const conversation of active) {
      if (conversation.assistantId) {
        const group = byAssistant.get(conversation.assistantId) ?? [];
        group.push(conversation);
        byAssistant.set(conversation.assistantId, group);
      }
      if (conversation.folderId) {
        const group = byFolder.get(conversation.folderId) ?? [];
        group.push(conversation);
        byFolder.set(conversation.folderId, group);
      }
    }
    return {
      pinned: active.filter((conversation) => conversation.pinned),
      recents: active.filter((conversation) => !conversation.pinned),
      byAssistant,
      byFolder,
    };
  }
  $: persistedConversations = conversations.filter((conversation) =>
    isPersistedConversationId(conversation.id),
  );
  $: navigation = indexConversations(persistedConversations);
  $: assistantNames = new Map(assistants.map((assistant) => [assistant.id, assistant.name]));
  $: solePersonal =
    assistants.length === 1 && assistants[0].name === 'Personal' ? assistants[0] : null;
  $: showAddMenu = !assistants.length || !!solePersonal || !folders.length;
  $: folderNames = new Map(folders.map((folder) => [folder.id, folder.name]));
  $: filteredConversations = persistedConversations
    .filter((conversation) => conversation.archived === archived)
    .filter((conversation) => {
      const terms = `${conversation.title} ${assistantNames.get(conversation.assistantId ?? '') ?? ''} ${folderNames.get(conversation.folderId ?? '') ?? ''}`;
      return terms.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase());
    })
    .sort((left, right) => right.updatedAt.localeCompare(left.updatedAt));
  $: historyGroups = groupHistory(filteredConversations.slice(0, listLimit));
  function groupHistory(items: Conversation[]) {
    const groups = new Map<string, Conversation[]>();
    for (const conversation of items) {
      const label = historyDateGroup(conversation.updatedAt);
      const group = groups.get(label) ?? [];
      group.push(conversation);
      groups.set(label, group);
    }
    return [...groups].map(([label, conversations]) => ({ label, conversations }));
  }
  function assistantIdentity(conversation: Conversation, names: Map<string, string>) {
    const name = names.get(conversation.assistantId ?? '') ?? '';
    return name === 'Personal' ? '' : name;
  }

  onMount(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(preferenceKey) ?? 'null');
      if (saved && typeof saved === 'object') {
        for (const section of ['assistants', 'folders', 'recents'] as Section[])
          if (typeof saved.sections?.[section] === 'boolean')
            expandedSections[section] = saved.sections[section];
        expandedSections = { ...expandedSections };
        if (Array.isArray(saved.assistants))
          expandedAssistants = saved.assistants.filter((id: unknown) => typeof id === 'string');
        if (Array.isArray(saved.folders))
          expandedFolders = saved.folders.filter((id: unknown) => typeof id === 'string');
      }
    } catch {
      // A damaged optional preference must not prevent navigation.
    }
  });
  function saveExpansion() {
    try {
      localStorage.setItem(
        preferenceKey,
        JSON.stringify({
          sections: expandedSections,
          assistants: expandedAssistants,
          folders: expandedFolders,
        }),
      );
    } catch {
      // Private storage restrictions affect only the preference.
    }
  }
  function toggleSection(section: Section) {
    expandedSections = { ...expandedSections, [section]: !expandedSections[section] };
    saveExpansion();
  }
  function toggleContainer(kind: 'assistants' | 'folders', id: string) {
    const values = kind === 'assistants' ? expandedAssistants : expandedFolders;
    const next = values.includes(id) ? values.filter((value) => value !== id) : [...values, id];
    if (kind === 'assistants') expandedAssistants = next;
    else expandedFolders = next;
    saveExpansion();
  }
  function showMore(kind: 'assistants' | 'folders', id: string) {
    const key = `${kind}:${id}`;
    resultLimits = { ...resultLimits, [key]: (resultLimits[key] ?? 4) + 10 };
  }
  function limit(kind: 'assistants' | 'folders', id: string) {
    return resultLimits[`${kind}:${id}`] ?? 4;
  }
  export async function openHistory(showArchived = false) {
    query = '';
    archived = showArchived;
    listLimit = 50;
    view = 'all';
    await tick();
    viewHeading?.focus();
  }
  export async function openSearch() {
    returnView = view === 'all' ? 'all' : 'home';
    if (returnView === 'home') archived = false;
    query = '';
    listLimit = 50;
    view = 'search';
    await tick();
    searchInput?.focus();
  }
  async function goBack() {
    if (view === 'search') {
      query = '';
      view = returnView;
    } else view = 'home';
    await tick();
    if (view === 'home') homeHeading?.focus();
    else viewHeading?.focus();
  }
  let drawerFocus: HTMLElement | null = null;
  let wasDrawerOpen = false;
  $: if (drawerOpen !== wasDrawerOpen) {
    wasDrawerOpen = drawerOpen;
    if (drawerOpen) {
      drawerFocus = document.activeElement as HTMLElement | null;
      tick().then(() =>
        [...(navigationElement?.querySelectorAll<HTMLElement>('button, input') ?? [])]
          .find((element) => getComputedStyle(element).display !== 'none')
          ?.focus(),
      );
    } else
      tick().then(() => {
        if (drawerFocus?.isConnected) drawerFocus.focus();
      });
  }
  function onKeydown(event: KeyboardEvent) {
    // A modal owns keyboard input while this drawer or its app shell is inert.
    if (navigationElement?.closest('[inert]')) return;
    if (drawerOpen && window.matchMedia?.('(max-width: 700px)').matches) {
      if (event.key === 'Escape') {
        event.preventDefault();
        onClose();
        return;
      }
      if (event.key === 'Tab') {
        const elements = [
          ...navigationElement.querySelectorAll<HTMLElement>(
            'button:not(:disabled), input:not(:disabled), select:not(:disabled)',
          ),
        ].filter((element) => getComputedStyle(element).display !== 'none');
        const first = elements[0],
          last = elements.at(-1);
        if (event.shiftKey && document.activeElement === first) {
          event.preventDefault();
          last?.focus();
        } else if (!event.shiftKey && document.activeElement === last) {
          event.preventDefault();
          first?.focus();
        }
      }
    }
    if (
      event.key === 'Escape' &&
      view !== 'home' &&
      navigationElement?.contains(document.activeElement)
    ) {
      event.preventDefault();
      goBack();
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />
<aside
  {inert}
  bind:this={navigationElement}
  class="navigation"
  class:mobile-open={drawerOpen}
  class:collapsed
  id="navigation-sidebar"
  role={drawerOpen ? 'dialog' : undefined}
  aria-modal={drawerOpen ? true : undefined}
  aria-label="Navigation"
>
  <div class="nav-head">
    {#if view === 'home'}
      <h1 bind:this={homeHeading} tabindex="-1"><ProductBrand /></h1>
    {:else}
      <button class="nav-back" onclick={goBack} aria-label="Back to navigation"
        ><Icon name="back" /><span>Back</span></button
      >
    {/if}
    <button
      class="icon-button desktop-only"
      type="button"
      onclick={onToggle}
      aria-label="Collapse sidebar"
      aria-controls="navigation-sidebar"
      aria-expanded={!collapsed}
      title="Collapse sidebar (Ctrl/Cmd+B)"><Icon name="sidebar" /></button
    >
    {#if view === 'home'}<button
        class="icon-button"
        onclick={openSearch}
        title="Search conversations"
        aria-label="Search conversations"><Icon name="search" /></button
      >{/if}
    <button class="icon-button mobile-only" onclick={onClose} aria-label="Close navigation"
      ><Icon name="close" /></button
    >
  </div>
  <div class="nav-scroll">
    {#if view === 'home'}
      <button class="new-chat" onclick={onNewChat}><Icon name="plus" />New chat</button>
      {#if solePersonal}
        <div class="container-heading">
          <button
            class="container-disclosure"
            onclick={() => onNewAssistantChat(solePersonal!.id)}
            aria-label="New conversation with Personal"
          >
            <Avatar value={solePersonal.avatar} fallback={solePersonal.name} /><span
              class="truncate">Personal</span
            >
          </button>
          <button
            class="row-action"
            onclick={() => onEditAssistant(solePersonal!)}
            aria-label="Edit assistant Personal"
            title="Edit assistant"><Icon name="more" /></button
          >
        </div>
      {:else if assistants.length}
        <div class="section-head">
          <h2>
            <button
              onclick={() => toggleSection('assistants')}
              aria-expanded={expandedSections.assistants}>Assistants</button
            >
          </h2>
          {#if !showAddMenu}<button
              class="icon-button"
              onclick={onNewAssistant}
              title="New assistant"
              aria-label="New assistant"><Icon name="plus" /></button
            >{/if}
        </div>
        {#if expandedSections.assistants}
          <div id="assistant-nav" class="nav-section">
            {#each assistants as assistant (assistant.id)}
              {@const children = navigation.byAssistant.get(assistant.id) ?? []}
              <div class="nav-container">
                <div class="container-heading">
                  <button
                    class="container-disclosure"
                    onclick={() => toggleContainer('assistants', assistant.id)}
                    aria-expanded={expandedAssistants.includes(assistant.id)}
                    aria-label="{expandedAssistants.includes(assistant.id)
                      ? 'Collapse'
                      : 'Expand'} assistant {assistant.name}"
                  >
                    <Avatar value={assistant.avatar} fallback={assistant.name} /><span
                      class="truncate">{assistant.name}</span
                    >
                  </button>
                  <button
                    class="row-action"
                    onclick={() => onNewAssistantChat(assistant.id)}
                    aria-label="New conversation with {assistant.name}"
                    title="New conversation with {assistant.name}"><Icon name="plus" /></button
                  >
                  <button
                    class="row-action"
                    onclick={() => onEditAssistant(assistant)}
                    aria-label="Edit assistant {assistant.name}"
                    title="Edit assistant"><Icon name="more" /></button
                  >
                </div>
                {#if expandedAssistants.includes(assistant.id)}
                  <div class="container-children">
                    <button class="child-action" onclick={() => onNewAssistantChat(assistant.id)}
                      ><Icon name="plus" />New conversation</button
                    >
                    {#each children.slice(0, limit('assistants', assistant.id)) as conversation (conversation.id)}
                      <ConversationNavItem
                        {conversation}
                        child
                        selected={selectedConversationId === conversation.id}
                        onSelect={onSelectConversation}
                        onAction={onConversationAction}
                      />
                    {:else}<p class="muted nav-empty">No conversations yet.</p>{/each}
                    {#if children.length > limit('assistants', assistant.id)}<button
                        class="show-more"
                        onclick={() => showMore('assistants', assistant.id)}>Show more</button
                      >{/if}
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      {/if}
      {#if showAddMenu}
        <NavigationAddMenu {onNewAssistant} {onNewFolder} />
      {/if}
      {#if folders.length}
        <div class="section-head spaced">
          <h2>
            <button
              onclick={() => toggleSection('folders')}
              aria-expanded={expandedSections.folders}>Folders</button
            >
          </h2>
          {#if !showAddMenu}<button
              class="icon-button"
              onclick={onNewFolder}
              title="New folder"
              aria-label="New folder"><Icon name="plus" /></button
            >{/if}
        </div>
        {#if expandedSections.folders}
          <div id="folder-nav" class="nav-section">
            {#each folders as folder (folder.id)}
              {@const children = navigation.byFolder.get(folder.id) ?? []}
              <div class="nav-container">
                <div class="container-heading">
                  <button
                    class="container-disclosure"
                    onclick={() => toggleContainer('folders', folder.id)}
                    aria-expanded={expandedFolders.includes(folder.id)}
                    aria-label="{expandedFolders.includes(folder.id)
                      ? 'Collapse'
                      : 'Expand'} folder {folder.name}"
                    ><span class="folder-mark"><Icon name="folder" /></span><span class="truncate"
                      >{folder.name}</span
                    ></button
                  >
                  <button
                    class="row-action"
                    onclick={() => onFolderAction(folder)}
                    aria-label="Rename or delete folder {folder.name}"
                    title="Rename or delete folder"><Icon name="more" /></button
                  >
                </div>
                {#if expandedFolders.includes(folder.id)}
                  <div class="container-children">
                    {#each children.slice(0, limit('folders', folder.id)) as conversation (conversation.id)}
                      <ConversationNavItem
                        {conversation}
                        child
                        selected={selectedConversationId === conversation.id}
                        onSelect={onSelectConversation}
                        onAction={onConversationAction}
                      />
                    {:else}<p class="muted nav-empty">No conversations yet.</p>{/each}
                    {#if children.length > limit('folders', folder.id)}<button
                        class="show-more"
                        onclick={() => showMore('folders', folder.id)}>Show more</button
                      >{/if}
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      {/if}
      {#if navigation.pinned.length}
        <div class="section-head spaced"><h2>Pinned</h2></div>
        <div class="nav-section">
          {#each navigation.pinned.slice(0, pinnedLimit) as conversation (conversation.id)}
            <ConversationNavItem
              {conversation}
              selected={selectedConversationId === conversation.id}
              onSelect={onSelectConversation}
              onAction={onConversationAction}
            />
          {/each}
          {#if navigation.pinned.length > pinnedLimit}<button
              class="show-more"
              onclick={() => (pinnedLimit += 10)}>Show more pinned</button
            >{/if}
        </div>
      {/if}
      <div class="section-head spaced">
        <h2>
          <button onclick={() => toggleSection('recents')} aria-expanded={expandedSections.recents}
            >Recents</button
          >
        </h2>
      </div>
      {#if expandedSections.recents}
        <div id="recent-nav" class="nav-section">
          {#each navigation.recents.slice(0, recentLimit) as conversation (conversation.id)}
            <ConversationNavItem
              {conversation}
              selected={selectedConversationId === conversation.id}
              onSelect={onSelectConversation}
              onAction={onConversationAction}
            />
          {/each}
          {#if navigation.recents.length > recentLimit}<button
              class="show-more"
              onclick={() => (recentLimit += 5)}>Show more</button
            >{/if}
        </div>
      {/if}
    {:else}
      <div class="view-heading">
        <h2 bind:this={viewHeading} tabindex="-1">
          {view === 'search' ? 'Search conversations' : 'All conversations'}
        </h2>
        {#if view === 'all'}<button
            class="icon-button"
            onclick={openSearch}
            title="Search conversations"
            aria-label="Search conversations"><Icon name="search" /></button
          >{/if}
      </div>
      {#if view === 'search'}<input
          bind:this={searchInput}
          class="search"
          aria-label="Search conversations"
          placeholder="Search conversations"
          bind:value={query}
        />{/if}
      <div class="history-filter">
        <Select
          label="Conversation status"
          labelHidden
          value={String(archived)}
          options={[
            { value: 'false', label: 'Active chats' },
            { value: 'true', label: 'Archived chats' },
          ]}
          onChange={(value) => (archived = value === 'true')}
        />
      </div>
      <div class="nav-results" aria-busy={searching}>
        {#if view === 'search' && query.trim()}
          {#if searching}<p class="hint" role="status">Searching…</p>{/if}
          {#if searchError}<p class="error small" role="alert">{searchError}</p>{/if}
          {#each searchResults as result, index (`${result.conversationId}:${result.messageId}:${result.category}:${index}`)}
            <button
              class="search-result conversation-nav-item"
              class:active={selectedConversationId === result.conversationId}
              onclick={() => onSelectConversation(result.conversationId, result.messageId)}
              aria-current={selectedConversationId === result.conversationId ? 'page' : undefined}
            >
              <strong class="conversation-nav-title">{result.title}</strong><span
                class="search-snippet">{result.snippet}</span
              ><small
                >{result.category === 'metadata'
                  ? 'Title, assistant or folder'
                  : result.category === 'attachment'
                    ? 'Attachment'
                    : 'Message'} · {new Date(result.createdAt).toLocaleDateString()}</small
              >
            </button>
          {/each}
          {#if !searching && !searchError && !searchResults.length}<p class="muted nav-empty">
              No conversations found.
            </p>{/if}
          {#if searchResults.length >= Math.min(listLimit, 200) && listLimit < 200}<button
              class="show-more"
              onclick={() => (listLimit += 50)}>Show more</button
            >{/if}
        {:else}
          {#each historyGroups as group (group.label)}
            <section class="history-group" aria-label={group.label}>
              <h3>{group.label}</h3>
              {#each group.conversations as conversation (conversation.id)}
                <ConversationNavItem
                  {conversation}
                  selected={selectedConversationId === conversation.id}
                  assistantName={assistantIdentity(conversation, assistantNames)}
                  onSelect={onSelectConversation}
                  onAction={onConversationAction}
                />
              {/each}
            </section>
          {:else}<p class="muted nav-empty">No conversations found.</p>{/each}
          {#if filteredConversations.length > listLimit}<button
              class="show-more"
              onclick={() => (listLimit += 50)}>Show more</button
            >{/if}
        {/if}
      </div>
    {/if}
  </div>
  <div class="nav-bottom" class:has-explorer={!!onExploreModels}>
    {#if onExploreModels}<button class="nav-explore" onclick={onExploreModels}
        ><Icon name="search" />Explore models</button
      >{/if}
    <button onclick={onSettings}><Icon name="settings" />Settings</button>
    <button onclick={onUsage}><Icon name="usage" />Usage</button>
  </div>
</aside>
