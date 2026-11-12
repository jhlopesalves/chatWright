<script lang="ts">
  import ProductBrand from './components/ProductBrand.svelte';
  import { onMount, tick } from 'svelte';
  import { api, errorText } from './lib/api';
  import { installAndroidBackHandler } from './lib/android-back';
  import type {
    Assistant,
    AssistantInput,
    Conversation,
    ConversationPatch,
    ConversationAction,
    Folder,
    GenerationSettings,
    Message,
    Model,
    ProviderId,
    Settings,
    StreamEvent,
    UsageSummary,
    OpenrouterSearchEngine,
    WebToolLimit,
    RequestMode,
  } from './lib/types';
  import { providerName } from './lib/types';
  import { createActionDialog } from './lib/action-dialog';
  import { isPersistedConversationId } from './lib/navigation';
  import { createConversationSession } from './lib/conversation-session';
  import { createUsageRefresh } from './lib/usage-refresh';
  import { markStartup } from './lib/startup-performance';
  import { normaliseModelChange, normaliseSettings } from './lib/generation-settings';
  import ModelPicker from './components/ModelPicker.svelte';
  import ModelExplorer from './components/ModelExplorer.svelte';
  import { modelKey, modelPreferences } from './lib/model-preferences';
  import { catalogueStale } from './lib/model-catalogue';
  import GenerationEditor from './components/GenerationEditor.svelte';
  import AssistantEditor from './components/AssistantEditor.svelte';
  import SettingsEditor from './components/SettingsEditor.svelte';
  import Composer from './components/Composer.svelte';
  import ArtifactPanel from './components/ArtifactPanel.svelte';
  import type { ArtifactCandidate } from './lib/artifacts';
  import MessageTimeline from './components/MessageTimeline.svelte';
  import CommandPalette from './components/CommandPalette.svelte';
  import Icon from './components/Icon.svelte';
  import {
    createGenerationController,
    isCancellationError,
    type SendPhase,
  } from './lib/generation';
  import { DraftStore } from './lib/drafts';
  import { modeCompatibilityError } from './lib/request-modes';
  import { supportsWeb, webCompatibilityError } from './lib/web';
  import { compatibilityError, requiredAttachments, type DraftAttachment } from './lib/attachments';
  import UsagePanel from './components/UsagePanel.svelte';
  import Avatar from './components/Avatar.svelte';
  import Dialog from './components/Dialog.svelte';
  import ActionDialog from './components/ActionDialog.svelte';
  import NavigationSidebar from './components/NavigationSidebar.svelte';
  import ConversationActions from './components/ConversationActions.svelte';
  import MoveConversationDialog from './components/MoveConversationDialog.svelte';
  import {
    applyAppearance,
    loadAppearance,
    saveAppearance,
    defaultAppearance,
    type AppearancePreferences,
  } from './lib/appearance';
  let appearance = { ...defaultAppearance };
  function changeAppearance(value: AppearancePreferences) {
    appearance = value;
    return saveAppearance(value);
  }

  const actions = createActionDialog();
  const actionRequest = actions.current;
  $: actionDialog = $actionRequest;
  const askAction = actions.ask;
  const answerAction = actions.answer;

  let settings: Settings = {
    personalInstructions: '',
    monthlyBudget: null,
    hasOpenrouterKey: false,
    hasOpenaiKey: false,
    openrouterSearchEngine: 'auto',
    maxWebToolCalls: 3,
  };
  let assistants: Assistant[] = [];
  let folders: Folder[] = [];
  let models: Model[] = [];
  let drawerOpen = false;
  let narrowViewport = false;
  let assistantEditor: Assistant | 'new' | null = null;
  let settingsOpen = false;
  let usageOpen = false;
  let explorerOpen = false;
  let explorerSuspended = false;
  let settingsInitialSection: 'providers' | undefined;
  $: configuredProviders = (['openrouter', 'openai'] as ProviderId[]).filter((provider) =>
    provider === 'openrouter' ? settings.hasOpenrouterKey : settings.hasOpenaiKey,
  );
  let refreshingProviders: ProviderId[] = [];
  let catalogueErrors: Partial<Record<ProviderId, string>> = {};
  let conversationSettingsOpen = false;
  let movingConversation: Conversation | null = null;
  let conversationSettingsDraft: GenerationSettings = {};
  let savingConversationSettings = false;
  let usageConversation: UsageSummary | null = null;
  let usageDay: UsageSummary | null = null;
  const monthlyUsage = createUsageRefresh(() => api.usage('month'));
  const monthlyValue = monthlyUsage.value;
  const monthlyError = monthlyUsage.error;
  $: usageMonth = $monthlyValue;
  let draft = '';
  let draftAttachments: DraftAttachment[] = [];
  let modeSelections = new Map<string, RequestMode[]>();
  $: selectedModes = selectedConversationId
    ? (modeSelections.get(selectedConversationId) ?? [])
    : [];
  function selectModes(modes: RequestMode[]) {
    if (selectedConversationId)
      modeSelections = new Map(modeSelections).set(selectedConversationId, modes);
  }
  const draftStore = new DraftStore();
  const attachmentDrafts = draftStore.attachments;
  let branching = false;
  let activeArtifact:
    (ArtifactCandidate & { conversationId: string; trigger: HTMLButtonElement }) | null = null;
  let artifactOverlay = false;
  $: if (activeArtifact && activeArtifact.conversationId !== selectedConversationId)
    activeArtifact = null;
  const drafts = draftStore.texts;
  let quickRoute: [ProviderId, string] | null = null;
  const generation = createGenerationController(
    flushDeltas,
    completeGeneration,
    (e) => setComposerError(errorText(e)),
    () => {
      void tick().then(() => monthlyUsage.refresh());
    },
  );
  const session = createConversationSession(
    generation.streams,
    generation.deleted,
    api,
    generation.cancelAndWait,
  );
  $: conversations = $session.conversations;
  $: pendingConversations = $session.pending;
  $: selectedConversationId = $session.selectedId;
  $: messages = $session.page.messages;
  $: messagesLoading = $session.loading;
  $: targetMessageId = $session.targetId;
  const phases = generation.phases;
  $: sendingConversationIds = new Set(
    [...$phases].filter(([, phase]) => !['idle', 'error'].includes(phase)).map(([id]) => id),
  );
  $: currentPhase = selectedConversationId
    ? ($phases.get(selectedConversationId) ?? 'idle')
    : 'idle';
  let composerErrors = new Map<string, string>();
  $: composerError = selectedConversationId
    ? (composerErrors.get(selectedConversationId) ?? '')
    : '';
  function setComposerError(value: string, id = selectedConversationId) {
    if (id) composerErrors = new Map(composerErrors).set(id, value);
  }
  const catalogueRequests = new Map<ProviderId, Promise<void>>();
  let sidebarCollapsed = false;
  let commandOpen = false;
  let sidebar: NavigationSidebar;
  let composer: Composer;
  let picker: ModelPicker;
  let conversationSettingsError = '';
  let error = '';
  let loading = true;
  const streams = generation.streams;
  const completedMessageIds = generation.completed;
  const deletedConversationIds = generation.deleted;
  let currentWebStatus: string | null = null;
  let usageDialogRequest = 0;
  const refreshConversations = session.refresh;
  function isSending(id: string | null) {
    return id !== null && sendingConversationIds.has(id);
  }
  function markSending(id: string, sending: boolean, phase: SendPhase = 'generating') {
    generation.phase(id, sending ? phase : 'idle');
  }
  function flushDeltas() {
    if (selectedConversationId) {
      session.flushStream();
      currentWebStatus = streams.get(selectedConversationId)?.webStatus ?? null;
    }
  }
  async function completeGeneration(event: StreamEvent) {
    const result = await api.generationResult(event.conversationId, event.messageId);
    if (deletedConversationIds.has(event.conversationId)) return;
    session.reconcile(result);
    if (selectedConversationId === event.conversationId) {
      currentWebStatus = null;
      if (
        event.error &&
        !(generation.wasStopped(event.conversationId) && isCancellationError(event.error))
      )
        setComposerError(event.error, event.conversationId);
    }
  }

  $: allConversations = [...pendingConversations, ...conversations];
  $: currentConversation = allConversations.find((c) => c.id === selectedConversationId) ?? null;
  $: currentPending = pendingConversations.some((chat) => chat.id === selectedConversationId);
  // Legacy Svelte tracks direct dependencies, not state read inside helper functions.
  $: currentSending =
    selectedConversationId !== null && sendingConversationIds.has(selectedConversationId);
  $: currentFailedTurn =
    !currentSending &&
    !$session.page.hasMoreAfter &&
    messages.some((message) => message.role === 'user') &&
    (messages.at(-1)?.role === 'user' ||
      (messages.at(-1)?.role === 'assistant' && messages.at(-1)?.status !== 'complete'));
  $: currentAssistant = assistants.find((a) => a.id === currentConversation?.assistantId) ?? null;
  $: selectedModel = models.find(
    (model) =>
      model.providerId === currentConversation?.providerId &&
      model.id === currentConversation?.modelId,
  );
  $: requiredInput = [
    ...$session.page.historyInput,
    ...requiredAttachments(messages, draftAttachments),
  ];
  $: inputError = compatibilityError(selectedModel, requiredInput, currentConversation?.providerId);
  $: webError = webCompatibilityError(selectedModel, currentConversation?.webMode ?? 'off');
  $: modeError = modeCompatibilityError(selectedModel, selectedModes);
  $: monthlyWarning =
    settings.monthlyBudget !== null &&
    usageMonth !== null &&
    usageMonth.costUsd >= settings.monthlyBudget * 0.8;

  async function loadAll() {
    try {
      const [
        loadedSettings,
        loadedAssistants,
        loadedConversations,
        loadedFolders,
        loadedModels,
        loadedRoute,
      ] = await Promise.all([
        api.settings(),
        api.assistants(),
        api.conversations(),
        api.folders(),
        api.models(),
        api.quickChatRoute(),
      ]);
      settings = loadedSettings;
      assistants = loadedAssistants;
      folders = loadedFolders;
      models = loadedModels;
      quickRoute = loadedRoute;
      session.initialise(loadedConversations);
      const mostRecent = loadedConversations.find((conversation) => !conversation.archived);
      loading = false;
      void tick().then(() => {
        markStartup('shell-mounted');
        markStartup('local-navigation-ready');
      });
      if (mostRecent) void openConversation(mostRecent.id).catch((e) => (error = errorText(e)));
      const providerRefreshes: Promise<void>[] = [];
      if (!settings.hasOpenrouterKey && !settings.hasOpenaiKey) settingsOpen = true;
      else {
        for (const provider of ['openrouter', 'openai'] as const) {
          const configured =
            provider === 'openrouter' ? settings.hasOpenrouterKey : settings.hasOpenaiKey;
          const cached = models.filter((model) => model.providerId === provider);
          const stale = !cached.length || catalogueStale(cached);
          if (configured && stale) providerRefreshes.push(refreshModels(provider));
        }
      }
      void Promise.allSettled(providerRefreshes).then(() =>
        markStartup('provider-refresh-settled'),
      );
      void monthlyUsage.refresh();
    } catch (e) {
      error = errorText(e);
    } finally {
      loading = false;
    }
  }
  onMount(() => {
    const removeAndroidBackHandler = installAndroidBackHandler((cause) => {
      error = errorText(cause);
    });
    narrowViewport = window.innerWidth <= 700;
    artifactOverlay = window.innerWidth < 1280;
    appearance = loadAppearance();
    applyAppearance(appearance);
    try {
      sidebarCollapsed = localStorage.getItem('personal-chat-sidebar-collapsed') === 'true';
    } catch {
      /* Session preference only. */
    }
    void generation
      .start()
      .then(loadAll)
      .catch((e) => {
        error = errorText(e);
        loading = false;
      });
    return () => {
      removeAndroidBackHandler();
      actions.dispose();
      generation.dispose();
      session.dispose();
      monthlyUsage.dispose();
      rememberDraft();
      draftStore.dispose();
    };
  });
  async function openConversation(id: string, messageId: string | null = null) {
    rememberDraft();
    draft = drafts.get(id) ?? '';
    draftAttachments = attachmentDrafts.get(id) ?? [];
    drawerOpen = false;
    currentWebStatus = streams.get(id)?.webStatus ?? null;
    await session.open(id, messageId);
    await tick();
    markStartup('selected-conversation-interactive');
  }
  function rememberDraft() {
    if (selectedConversationId) {
      draftStore.remember(selectedConversationId, draft, draftAttachments);
    }
  }
  /** Coalesce a provider's refresh; other providers settle independently. */
  function refreshModels(providerId: ProviderId): Promise<void> {
    const pending = catalogueRequests.get(providerId);
    if (pending) return pending;
    refreshingProviders = [...refreshingProviders, providerId];
    catalogueErrors = { ...catalogueErrors, [providerId]: '' };
    const request = (async () => {
      try {
        const refreshed = await api.refreshModels(providerId);
        // IPC returns the complete catalogue. Merge only this operation's provider
        // so concurrent responses cannot restore another provider's old snapshot.
        models = [
          ...models.filter((model) => model.providerId !== providerId),
          ...refreshed.filter((model) => model.providerId === providerId),
        ];
      } catch (cause) {
        const message = `${providerName(providerId)} catalogue refresh failed: ${errorText(cause)}. Cached models remain available. Check provider settings and retry when reachable.`;
        catalogueErrors = { ...catalogueErrors, [providerId]: message };
      } finally {
        refreshingProviders = refreshingProviders.filter((provider) => provider !== providerId);
        catalogueRequests.delete(providerId);
      }
    })();
    catalogueRequests.set(providerId, request);
    return request;
  }
  async function saveSettings(
    instructions: string,
    budget: number | null,
    openrouterKey: string | null,
    openaiKey: string | null,
    openrouterSearchEngine: OpenrouterSearchEngine,
    maxWebToolCalls: WebToolLimit,
  ) {
    settings = await api.saveSettings(
      instructions,
      budget,
      openrouterKey,
      openaiKey,
      openrouterSearchEngine,
      maxWebToolCalls,
    );
    settingsOpen = false;
    settingsInitialSection = undefined;
    // Read validity persisted with the credential save, keeping cached rows.
    models = await api.models();
    // Refresh errors have their own provider state and must not masquerade as a
    // failed Settings save after its persistence has already succeeded.
    await Promise.allSettled(
      (['openrouter', 'openai'] as const).map(async (provider) => {
        const pending = catalogueRequests.get(provider);
        if (pending) {
          await pending;
          // Reconcile an operation started before the save. Wait only for
          // this provider; another provider must be able to refresh now.
          const persisted = await api.models();
          models = [
            ...models.filter((model) => model.providerId !== provider),
            ...persisted.filter((model) => model.providerId === provider),
          ];
        }
        const configured =
          provider === 'openrouter' ? settings.hasOpenrouterKey : settings.hasOpenaiKey;
        if (!configured) {
          catalogueErrors = { ...catalogueErrors, [provider]: '' };
        } else {
          const cached = models.filter((model) => model.providerId === provider);
          if (!cached.length || catalogueStale(cached)) await refreshModels(provider);
        }
      }),
    );
    await monthlyUsage.refresh();
  }
  async function saveAssistant(input: AssistantInput) {
    await api.saveAssistant(input);
    assistants = await api.assistants();
    assistantEditor = null;
  }
  async function removeAssistant(assistant: Assistant, withConversations = false) {
    const linkedIds = conversations
      .filter((chat) => chat.assistantId === assistant.id)
      .map((chat) => chat.id);
    const linked = linkedIds.length;
    const pendingCount = pendingConversations.filter(
      (chat) => chat.assistantId === assistant.id,
    ).length;
    const selectedWasLinked = currentConversation?.assistantId === assistant.id;
    if (withConversations) {
      const phrase = `DELETE ${assistant.name}`;
      if (
        (await askAction({
          title: 'Delete assistant and chats',
          description: `This permanently deletes ${assistant.name}, ${linked} saved conversation(s), their messages, and ${pendingCount} unsaved chat(s).`,
          confirmLabel: 'Delete assistant and chats',
          destructive: true,
          inputLabel: 'Confirmation phrase',
          requiredPhrase: phrase,
        })) !== phrase
      )
        return;
    } else if (
      (await askAction({
        title: 'Delete assistant',
        description: `Delete assistant “${assistant.name}”? Its ${linked} conversation(s) will become ordinary chats and keep their messages.`,
        confirmLabel: 'Delete assistant, keep chats',
        destructive: true,
      })) === null
    )
      return;
    try {
      await Promise.all(
        allConversations
          .filter((chat) => chat.assistantId === assistant.id)
          .map((chat) => generation.cancelAndWait(chat.id)),
      );
      if (withConversations) await api.deleteAssistantWithConversations(assistant.id);
      else await api.deleteAssistant(assistant.id);
      const removedIds = session.assistantRemoved(assistant.id, withConversations);
      if (withConversations) {
        for (const id of removedIds) {
          markSending(id, false);
          draftStore.delete(id);
        }
        if (selectedWasLinked) {
          draft = '';
          draftAttachments = [];
        }
      }
      assistants = await api.assistants();
      await refreshConversations();
      assistantEditor = null;
    } catch (e) {
      error = errorText(e);
    }
  }
  async function newConversation(
    assistantId: string | null = null,
    routeOverride: [ProviderId, string] | null = null,
  ) {
    try {
      const assistant = assistants.find((item) => item.id === assistantId);
      if (assistantId && !assistant) throw new Error('Assistant no longer exists');
      const configured = (id: ProviderId) => configuredProviders.includes(id);
      if (assistant && !configured(assistant.providerId))
        throw new Error(
          `Configure ${providerName(assistant.providerId)} in Settings → Providers before starting a chat with “${assistant.name}”.`,
        );
      if (
        routeOverride &&
        (!configured(routeOverride[0]) ||
          !models.some(
            (model) => model.providerId === routeOverride[0] && model.id === routeOverride[1],
          ))
      )
        throw new Error(
          'This model is no longer available. Refresh the catalogue or configure its provider.',
        );
      const preferred =
        routeOverride ??
        (quickRoute &&
        configured(quickRoute[0]) &&
        models.some((m) => m.providerId === quickRoute![0] && m.id === quickRoute![1])
          ? quickRoute
          : null);
      const fallback = models.find((m) => configured(m.providerId));
      if (!assistantId && !preferred && !fallback) {
        settingsOpen = true;
        error = 'Configure a provider and refresh its models to start a new chat.';
        return;
      }
      const route: [ProviderId, string] = assistant
        ? [assistant.providerId, assistant.modelId]
        : (preferred ?? [fallback!.providerId, fallback!.id]);
      const id = session.newChat({
        assistantId,
        folderId: null,
        webMode: 'off',
        providerId: route[0],
        modelId: route[1],
        generationSettings: normaliseSettings(
          structuredClone(assistant?.generationSettings ?? {}),
          models.find((model) => model.providerId === route[0] && model.id === route[1]),
        ),
      });
      await openConversation(id);
      const usedModel = models.find(
        (model) => model.providerId === route[0] && model.id === route[1],
      );
      if (usedModel) modelPreferences.remember(usedModel);
    } catch (e) {
      error = errorText(e);
    }
  }
  async function patchConversation(id: string, patch: ConversationPatch) {
    try {
      const changesRoute = patch.providerId !== undefined || patch.modelId !== undefined;
      if (changesRoute && isSending(id)) return false;
      const previous = allConversations.find((chat) => chat.id === id);
      if (changesRoute && previous) {
        const provider = patch.providerId ?? previous.providerId;
        if (!configuredProviders.includes(provider)) {
          error = `Configure ${providerName(provider)} in Settings before selecting this route.`;
          return false;
        }
      }
      if (
        previous &&
        patch.providerId &&
        patch.providerId !== previous.providerId &&
        isPersistedConversationId(id)
      ) {
        // Check persisted history, not the currently mounted page: a selected
        // conversation may still be loading or the user may have navigated away.
        const history = await api.messagePage(id, { limit: 1 });
        if (
          history.messages.length &&
          (await askAction({
            title: 'Change provider',
            description: `Change from ${providerName(previous.providerId)} to ${providerName(patch.providerId)}? Relevant prior messages and attachments may be sent to ${providerName(patch.providerId)} on subsequent requests.`,
            confirmLabel: 'Change provider',
          })) === null
        )
          return false;
      }
      if (previous && (patch.providerId !== undefined || patch.modelId !== undefined)) {
        const provider = patch.providerId ?? previous.providerId;
        const modelId = patch.modelId ?? previous.modelId;
        patch = {
          ...patch,
          generationSettings: normaliseModelChange(
            previous.generationSettings,
            models.find(
              (model) => model.providerId === previous.providerId && model.id === previous.modelId,
            ),
            models.find((model) => model.providerId === provider && model.id === modelId),
          ),
        };
      }
      // Consent/history lookup can yield while a send starts in this conversation.
      if (changesRoute && isSending(id)) return false;
      const updated = await session.patch(id, patch);
      if (changesRoute) {
        const usedModel = models.find(
          (model) => model.providerId === updated.providerId && model.id === updated.modelId,
        );
        if (usedModel) modelPreferences.remember(usedModel);
      }
      if (!updated.assistantId) quickRoute = [updated.providerId, updated.modelId];
      return true;
    } catch (e) {
      error = errorText(e);
      return false;
    }
  }
  async function exploreModels() {
    drawerOpen = false;
    // Let the mobile drawer restore its opener before the dialog captures focus.
    await tick();
    explorerOpen = true;
  }
  async function configureProviders() {
    explorerOpen = false;
    await tick();
    settingsInitialSection = 'providers';
    settingsOpen = true;
  }
  async function useExplorerModel(model: Model, newChat = false) {
    if (explorerSuspended || !configuredProviders.includes(model.providerId)) return;
    const conversationId = currentConversation?.id;
    if (newChat) {
      explorerOpen = false;
      await tick();
      await newConversation(null, [model.providerId, model.id]);
      return;
    }
    if (!conversationId) return;
    // Keep the browsing DOM and scroll offsets while consent owns the sole modal.
    explorerSuspended = true;
    await tick();
    try {
      if (
        await patchConversation(conversationId, { providerId: model.providerId, modelId: model.id })
      )
        explorerOpen = false;
    } finally {
      // Confirmation teardown must restore inert siblings before Explorer resumes.
      await tick();
      explorerSuspended = false;
    }
  }
  async function moveConversation(id: string, folderId: string | null) {
    await session.patch(id, { folderId });
  }
  function editConversationSettings(conversation: Conversation) {
    conversationSettingsError = '';
    conversationSettingsDraft = structuredClone(conversation.generationSettings);
    conversationSettingsOpen = true;
  }
  $: conversationSettingsDirty =
    !!currentConversation &&
    JSON.stringify(conversationSettingsDraft) !==
      JSON.stringify(currentConversation.generationSettings);
  async function saveConversationSettings() {
    if (!currentConversation) return;
    savingConversationSettings = true;
    try {
      await session.patch(currentConversation.id, {
        generationSettings: structuredClone(conversationSettingsDraft),
      });
      conversationSettingsOpen = false;
    } catch (e) {
      conversationSettingsError = errorText(e);
    } finally {
      savingConversationSettings = false;
    }
  }
  async function renameConversation(c: Conversation) {
    const title = await askAction({
      title: 'Rename conversation',
      description: 'Choose a title for this conversation.',
      confirmLabel: 'Rename',
      inputLabel: 'Conversation title',
      initialValue: c.title,
    });
    if (title?.trim()) await patchConversation(c.id, { title: title.trim() });
  }
  function conversationAction(action: ConversationAction, conversation: Conversation) {
    switch (action) {
      case 'rename':
        return void renameConversation(conversation);
      case 'pin':
        return void patchConversation(conversation.id, { pinned: !conversation.pinned });
      case 'archive':
        return void patchConversation(conversation.id, { archived: !conversation.archived });
      case 'move':
        movingConversation = conversation;
        return;
      case 'delete':
        return void removeConversation(conversation);
    }
  }
  async function showHistory(archived: boolean) {
    sidebarCollapsed = false;
    if (narrowViewport) drawerOpen = true;
    await tick();
    await sidebar.openHistory(archived);
  }
  async function removeConversation(c: Conversation) {
    if (
      (await askAction({
        title: pendingConversations.some((chat) => chat.id === c.id)
          ? 'Discard unsaved chat'
          : 'Delete conversation',
        description: pendingConversations.some((chat) => chat.id === c.id)
          ? 'Discard this unsaved chat and its draft?'
          : `Delete “${c.title}” and its messages?`,
        confirmLabel: pendingConversations.some((chat) => chat.id === c.id)
          ? 'Discard chat'
          : 'Delete conversation',
        destructive: true,
      })) === null
    )
      return;
    try {
      const wasSelected = selectedConversationId === c.id;
      await session.remove(c.id);
      markSending(c.id, false);
      if (wasSelected) {
        draft = '';
        draftAttachments = [];
      }
      draftStore.delete(c.id);
      modeSelections = new Map([...modeSelections].filter(([id]) => id !== c.id));
      composerErrors.delete(c.id);
    } catch (e) {
      error = errorText(e);
    }
  }
  async function addFolder() {
    const name = await askAction({
      title: 'New folder',
      description: 'Create a folder for conversations.',
      confirmLabel: 'Create folder',
      inputLabel: 'Folder name',
    });
    if (!name?.trim()) return;
    try {
      await api.saveFolder(name.trim());
      folders = await api.folders();
    } catch (e) {
      error = errorText(e);
    }
  }
  async function folderAction(folder: Folder) {
    const name = await askAction({
      title: 'Folder',
      description: 'Rename this folder or delete it.',
      confirmLabel: 'Rename folder',
      inputLabel: 'Folder name',
      initialValue: folder.name,
      onDelete: () => removeFolder(folder),
    });
    if (name === null) return;
    try {
      await api.saveFolder(name.trim(), folder.id);
      folders = await api.folders();
    } catch (e) {
      error = errorText(e);
    }
  }
  async function removeFolder(folder: Folder) {
    if (
      (await askAction({
        title: 'Delete folder',
        description: `Delete folder “${folder.name}”? Conversations will become unfiled.`,
        confirmLabel: 'Delete folder',
        destructive: true,
      })) === null
    )
      return;
    try {
      await api.deleteFolder(folder.id);
      session.folderRemoved(folder.id);
      await refreshConversations();
      folders = await api.folders();
    } catch (e) {
      error = errorText(e);
    }
  }
  function clearSentDraft(id: string, attachments: DraftAttachment[], sentText: string) {
    const remaining = draftStore.consumeSent(id, sentText, attachments);
    if (selectedConversationId === id) {
      draft = remaining.text;
      draftAttachments = remaining.attachments;
    }
  }

  async function branchFrom(message: Message, editedContent?: string) {
    if (
      !selectedConversationId ||
      currentSending ||
      currentPending ||
      message.status !== 'complete' ||
      branching
    )
      return;
    branching = true;
    error = '';
    try {
      rememberDraft();
      const branch = await session.branch(selectedConversationId, message.id, editedContent);
      draft = drafts.get(branch.id) ?? '';
      draftAttachments = attachmentDrafts.get(branch.id) ?? [];
      drawerOpen = false;
      currentWebStatus = null;
      void monthlyUsage.refresh();
      return branch;
    } catch (e) {
      if (editedContent !== undefined) throw e;
      error = errorText(e);
    } finally {
      branching = false;
    }
  }
  async function editAndResend(message: Message, content: string) {
    const branch = await branchFrom(message, content);
    if (!branch) throw new Error('Wait for the current operation to finish before editing.');
    await tick();
    composer?.focus();
    if (selectedConversationId === branch.id && !messagesLoading) await send(true);
  }
  async function regenerateFrom(prompt: Message) {
    // The existing branch API retains the exact prefix and persisted attachments.
    // Retry then generates from that user turn, without replaying the old answer.
    const branch = await branchFrom(prompt);
    if (!branch) return;
    await tick();
    if (selectedConversationId === branch.id && !messagesLoading) await send(true);
  }
  async function send(retry = false) {
    if (!selectedConversationId || isSending(selectedConversationId) || branching) return;
    const sendingId = selectedConversationId;
    const sentText = draft;
    const content = draft.trim();
    const files = retry ? [] : [...draftAttachments];
    const modes = retry ? [] : [...selectedModes];
    if (!retry && !content && !files.length) return;
    const modeCompatibility = modeCompatibilityError(selectedModel, modes);
    if (modeCompatibility) {
      setComposerError(modeCompatibility);
      return;
    }
    const compatibility = compatibilityError(
      selectedModel,
      [...$session.page.historyInput, ...requiredAttachments(messages, files)],
      currentConversation?.providerId,
    );
    if (compatibility) {
      setComposerError(compatibility);
      return;
    }
    const webCompatibility = webCompatibilityError(
      selectedModel,
      retry && [...messages].reverse().find((message) => message.role === 'user')?.studyResponse
        ? 'off'
        : (currentConversation?.webMode ?? 'off'),
    );
    if (webCompatibility) {
      setComposerError(webCompatibility);
      return;
    }
    rememberDraft();
    await generation.send(
      {
        id: selectedConversationId,
        content,
        sentText,
        files,
        retry,
        modes,
        pending: pendingConversations.find((chat) => chat.id === selectedConversationId),
      },
      {
        session,
        consumeDraft: clearSentDraft,
        onAccepted: () => {
          modeSelections = new Map(modeSelections).set(sendingId, []);
        },
        onError: (value, id) => {
          setComposerError(value, id);
          if (value && selectedConversationId === id) currentWebStatus = null;
        },
        onRoute: (conversation) => {
          if (!conversation.assistantId)
            quickRoute = [conversation.providerId, conversation.modelId];
        },
      },
    );
  }
  async function answerActivity(surfaceId: string, content: string): Promise<boolean> {
    if (!selectedConversationId || currentSending || messagesLoading || branching || currentPending)
      return false;
    const id = selectedConversationId;
    const compatibility =
      modeCompatibilityError(selectedModel, ['study']) ||
      compatibilityError(
        selectedModel,
        [...$session.page.historyInput, ...requiredAttachments(messages)],
        currentConversation?.providerId,
      );
    if (compatibility) throw new Error(compatibility);
    let failure = '';
    const accepted = await generation.send(
      {
        id,
        content,
        sentText: '',
        files: [],
        retry: false,
        modes: ['study'],
        activitySurfaceId: surfaceId,
      },
      {
        session,
        consumeDraft: () => {},
        onRoute: () => {},
        onError: (value) => {
          failure = value;
          setComposerError(value, id);
        },
      },
    );
    if (!accepted && failure) throw new Error(failure);
    return accepted;
  }
  let usageError = '';
  async function showUsage() {
    const request = ++usageDialogRequest;
    const conversationId = selectedConversationId;
    usageOpen = true;
    usageError = '';
    try {
      const [conversation, day] = await Promise.all([
        conversationId ? api.usage('conversation', conversationId) : Promise.resolve(null),
        api.usage('day'),
        monthlyUsage.refresh(),
      ]);
      if (request !== usageDialogRequest || conversationId !== selectedConversationId) return;
      usageConversation = conversation;
      usageDay = day;
    } catch (e) {
      if (request === usageDialogRequest) usageError = errorText(e);
    }
  }
  async function stopGeneration() {
    const id = selectedConversationId;
    if (!id) return;
    try {
      await generation.stop(id);
    } catch (e) {
      setComposerError(errorText(e), id);
    }
  }
  function toggleSidebar() {
    if (window.matchMedia?.('(max-width: 700px)').matches) drawerOpen = !drawerOpen;
    else {
      const restore =
        document.activeElement?.getAttribute('aria-controls') === 'navigation-sidebar';
      sidebarCollapsed = !sidebarCollapsed;
      try {
        localStorage.setItem('personal-chat-sidebar-collapsed', String(sidebarCollapsed));
      } catch {
        /* Session-only fallback. */
      }
      if (restore)
        void tick().then(() =>
          document
            .querySelector<HTMLButtonElement>(
              sidebarCollapsed
                ? '.chat-area [aria-controls="navigation-sidebar"]'
                : '.nav-head [aria-controls="navigation-sidebar"]',
            )
            ?.focus(),
        );
    }
  }
  async function searchChats() {
    if (window.matchMedia?.('(max-width: 700px)').matches) drawerOpen = true;
    else sidebarCollapsed = false;
    await tick();
    sidebar?.openSearch();
  }
  function command(id: string) {
    if (id === 'new') void newConversation();
    else if (id === 'search') void searchChats();
    else if (id === 'sidebar') toggleSidebar();
    else if (id === 'composer') composer?.focus();
    else if (id === 'model') void picker?.show();
    else if (id === 'web' && currentConversation && !currentSending)
      void patchConversation(currentConversation.id, {
        webMode: currentConversation.webMode === 'auto' ? 'off' : 'auto',
      });
    else if (id === 'settings') settingsOpen = true;
    else if (id === 'usage') void showUsage();
  }
  function shortcut(event: KeyboardEvent) {
    if (
      !(event.ctrlKey || event.metaKey) ||
      event.altKey ||
      event.isComposing ||
      event.keyCode === 229
    )
      return;
    const key = event.key.toLowerCase();
    if (commandOpen && key !== 'k') return;
    if (document.querySelector('[role="dialog"]') && !commandOpen) return;
    if (key === 'k' && !event.shiftKey) {
      event.preventDefault();
      commandOpen = !commandOpen;
    } else if (key === 'b' && !event.shiftKey) {
      event.preventDefault();
      toggleSidebar();
    } else if (key === 'f' && event.shiftKey) {
      event.preventDefault();
      void searchChats();
    } else if (
      key === 'n' &&
      !event.shiftKey &&
      !(
        event.target instanceof HTMLElement &&
        event.target.closest('input, textarea, [contenteditable="true"]')
      )
    ) {
      event.preventDefault();
      void newConversation();
    }
  }
</script>

<svelte:window
  onkeydown={shortcut}
  onresize={() => {
    narrowViewport = window.innerWidth <= 700;
    artifactOverlay = window.innerWidth < 1280;
    if (!narrowViewport) drawerOpen = false;
  }}
/>
{#if commandOpen}<CommandPalette
    onClose={() => (commandOpen = false)}
    onExecute={command}
    chatAvailable={!!currentConversation}
    webAvailable={!!currentConversation &&
      !currentSending &&
      (supportsWeb(selectedModel) || currentConversation.webMode === 'auto')}
  />{/if}
{#if loading}<div class="loading">Opening ChatWright…</div>{:else}
  <div
    class="app-shell"
    class:sidebar-collapsed={sidebarCollapsed}
    class:artifact-open={!!activeArtifact}
  >
    <NavigationSidebar
      bind:this={sidebar}
      collapsed={sidebarCollapsed}
      inert={!!activeArtifact && artifactOverlay}
      onToggle={toggleSidebar}
      {assistants}
      {folders}
      conversations={allConversations}
      {selectedConversationId}
      {drawerOpen}
      onClose={() => (drawerOpen = false)}
      onNewChat={() => newConversation()}
      onNewAssistant={() => (assistantEditor = 'new')}
      onEditAssistant={(assistant) => (assistantEditor = assistant)}
      onNewAssistantChat={(assistantId) => newConversation(assistantId)}
      onNewFolder={addFolder}
      onFolderAction={folderAction}
      onSelectConversation={(id, messageId) =>
        openConversation(id, messageId).catch((e) => (error = errorText(e)))}
      onConversationAction={conversationAction}
      onSettings={() => (settingsOpen = true)}
      onUsage={showUsage}
      onExploreModels={exploreModels}
    />
    {#if drawerOpen}<button
        class="drawer-shade mobile-only"
        aria-label="Close navigation"
        onclick={() => (drawerOpen = false)}
      ></button>{/if}
    <main class="chat-area" inert={drawerOpen || (!!activeArtifact && artifactOverlay)}>
      {#if currentConversation}
        <header class="chat-header">
          {#if narrowViewport || sidebarCollapsed}
            <button
              class="icon-button"
              onclick={toggleSidebar}
              aria-label="Toggle navigation"
              aria-controls="navigation-sidebar"
              aria-expanded={narrowViewport ? drawerOpen : !sidebarCollapsed}
              ><Icon name="sidebar" /></button
            >
          {/if}
          <div class="chat-heading">
            <strong>{currentConversation.title}</strong>
            <div class="chat-context">
              <ModelPicker
                bind:this={picker}
                {models}
                {configuredProviders}
                disabled={currentSending}
                {requiredInput}
                webMode={currentConversation.webMode ?? 'off'}
                providerId={currentConversation.providerId}
                modelId={currentConversation.modelId}
                onSelect={(providerId, modelId) =>
                  patchConversation(currentConversation!.id, { providerId, modelId })}
                onExplore={exploreModels}
                onConfigureProviders={configureProviders}
                onSettings={() => editConversationSettings(currentConversation!)}
              />
            </div>
            {#if currentPending}<small
                >Unsaved{currentAssistant ? ` · ${currentAssistant.name}` : ''}</small
              >{/if}
          </div>
          <ConversationActions
            conversation={currentConversation}
            pending={currentPending}
            onAction={conversationAction}
          />
        </header>
        {#if currentConversation.branchedFromConversationId || currentConversation.branchedFromMessageId || messages.some((message) => message.provenance === 'branch_copy')}
          <p class="branch-provenance">
            {#if currentConversation.branchedFromConversationId || currentConversation.branchedFromMessageId}
              Branched from “{conversations.find(
                (chat) => chat.id === currentConversation?.branchedFromConversationId,
              )?.title ?? 'a previous conversation'}”
            {:else}
              Copied branch history; source conversation unavailable.
            {/if}{!$session.page.hasMoreAfter &&
            messages.filter((message) => message.provenance === 'branch_copy').at(-1)?.createdAt
              ? ` · ${new Date(messages.filter((message) => message.provenance === 'branch_copy').at(-1)!.createdAt).toLocaleString()}`
              : ''}
          </p>
        {:else if messages.some((message) => message.provenance === 'legacy_unknown' && message.usageLocal === false)}
          <p class="branch-provenance">
            Historical content; origin unconfirmed. Excluded from local request usage.
          </p>
        {/if}
        <MessageTimeline
          {messages}
          {models}
          conversationId={currentConversation.id}
          loading={messagesLoading}
          sending={currentSending}
          {branching}
          pending={currentPending}
          failedTurn={currentFailedTurn}
          {targetMessageId}
          hasMoreBefore={$session.page.hasMoreBefore}
          hasMoreAfter={$session.page.hasMoreAfter}
          loadingBefore={$session.loadingBefore}
          loadingAfter={$session.loadingAfter}
          historyError={$session.historyError}
          onLoadBefore={() => session.loadMore('before')}
          onLoadAfter={() => session.loadMore('after')}
          onLatest={() =>
            session.latest().catch((e) => {
              error = errorText(e);
            })}
          onBranch={branchFrom}
          onRetry={() => send(true)}
          onRegenerate={regenerateFrom}
          onEdit={editAndResend}
          onActivityAnswer={answerActivity}
          onArtifact={(artifact, trigger) =>
            (activeArtifact = { ...artifact, conversationId: currentConversation!.id, trigger })}
        >
          <div slot="empty" class="empty-chat">
            {#if currentAssistant}<Avatar
                value={currentAssistant.avatar}
                fallback={currentAssistant.name}
                large
              />{/if}
            <h2>{currentAssistant?.name ?? 'New chat'}</h2>
            <p>
              {currentAssistant?.description ||
                `${selectedModel?.name ?? currentConversation.modelId} · ${providerName(currentConversation.providerId)}`}
            </p>
            <p class="hint">
              Attach a file with the composer{supportsWeb(selectedModel)
                ? ' · Enable Web Auto for current information'
                : ''}
            </p>
          </div>
        </MessageTimeline>
        <div class="composer-wrap">
          {#if monthlyWarning}<div class="budget-warning">
              Accounted monthly cost is approaching or above your ${settings.monthlyBudget?.toFixed(
                2,
              )} budget.{usageMonth?.estimatedCostUsd
                ? ' Includes local estimates.'
                : ''}{usageMonth?.unknownCostCount
                ? ' Requests with unknown cost are excluded.'
                : ''}
              <button onclick={showUsage}>View usage</button>
            </div>{/if}
          {#if inputError}<p class="error small" role="alert">{inputError}</p>{/if}
          {#if webError}<p class="error small" role="alert">{webError}</p>{/if}
          {#if modeError}<p class="error small" role="alert">{modeError}</p>{/if}
          {#if composerError}<p class="error small" role="alert">{composerError}</p>{/if}
          <Composer
            bind:this={composer}
            value={draft}
            attachments={draftAttachments}
            conversationId={currentConversation.id}
            phase={currentPhase}
            webStatus={currentWebStatus}
            modes={selectedModes}
            webMode={currentConversation.webMode ?? 'off'}
            model={selectedModel}
            onModesChange={selectModes}
            onWebChange={(webMode) => patchConversation(currentConversation!.id, { webMode })}
            blocked={!!inputError || !!webError || !!modeError || messagesLoading || branching}
            placeholder={`Message ${currentAssistant?.name ?? 'assistant'}…`}
            textSize={appearance.textSize}
            onChange={(value, files) => {
              draft = value;
              draftAttachments = files;
              rememberDraft();
            }}
            onSend={() => send()}
            onStop={stopGeneration}
            onError={setComposerError}
          />
        </div>
      {:else}
        <div class="welcome">
          {#if narrowViewport || sidebarCollapsed}
            <button
              class="icon-button"
              onclick={toggleSidebar}
              aria-label="Toggle navigation"
              aria-controls="navigation-sidebar"
              aria-expanded={narrowViewport ? drawerOpen : !sidebarCollapsed}
              ><Icon name="sidebar" /></button
            >
          {/if}
          <h2><ProductBrand /></h2>
          <p>Choose a conversation or start a new chat.</p>
          <button class="primary" onclick={() => newConversation()}>New chat</button>
        </div>
      {/if}
    </main>
    {#if activeArtifact}{#key activeArtifact.id}
        <ArtifactPanel
          artifact={activeArtifact}
          returnFocus={activeArtifact.trigger}
          overlay={artifactOverlay}
          onClose={() => (activeArtifact = null)}
        />
      {/key}{/if}
  </div>
{/if}
{#if error}<div class="toast-error" role="alert">
    <span>{error}</span><button onclick={() => (error = '')} aria-label="Dismiss error"
      ><Icon name="close" /></button
    >
  </div>{/if}
{#if explorerOpen}<ModelExplorer
    {models}
    suspended={explorerSuspended}
    {refreshingProviders}
    refreshErrors={catalogueErrors}
    {configuredProviders}
    currentAvailable={!!currentConversation}
    currentBusy={currentSending}
    currentLoading={messagesLoading}
    currentKey={currentConversation
      ? modelKey({ providerId: currentConversation.providerId, id: currentConversation.modelId })
      : ''}
    {requiredInput}
    modes={selectedModes}
    webMode={currentConversation?.webMode ?? 'off'}
    onClose={() => (explorerOpen = false)}
    onUse={(model) => useExplorerModel(model)}
    onNewChat={(model) => useExplorerModel(model, true)}
    onSettings={configureProviders}
    onRefresh={refreshModels}
  />{/if}
{#if assistantEditor}<AssistantEditor
    assistant={assistantEditor === 'new' ? null : assistantEditor}
    {models}
    {configuredProviders}
    onConfigureProviders={configureProviders}
    onSave={saveAssistant}
    onDelete={(assistant) => removeAssistant(assistant)}
    onDeleteWithConversations={(assistant) => removeAssistant(assistant, true)}
    onClose={() => (assistantEditor = null)}
  />{/if}
{#if settingsOpen}<SettingsEditor
    {settings}
    initialSection={settingsInitialSection}
    {models}
    {refreshingProviders}
    refreshErrors={catalogueErrors}
    {appearance}
    onAppearanceChange={changeAppearance}
    onSave={saveSettings}
    onRefresh={refreshModels}
    onHistory={showHistory}
    onClose={() => {
      settingsOpen = false;
      settingsInitialSection = undefined;
    }}
  />{/if}
{#if usageOpen}<UsagePanel
    conversation={usageConversation}
    day={usageDay}
    month={usageMonth}
    budget={settings.monthlyBudget}
    {models}
    error={usageError || $monthlyError}
    onClose={() => {
      usageOpen = false;
      usageDialogRequest++;
    }}
  />{/if}
{#if conversationSettingsOpen && currentConversation}
  <Dialog
    title="Conversation model settings"
    dirty={conversationSettingsDirty}
    onClose={() => (conversationSettingsOpen = false)}
  >
    <p class="hint">Changes here affect this conversation only.</p>
    <GenerationEditor
      settings={conversationSettingsDraft}
      model={models.find(
        (m) =>
          m.providerId === currentConversation?.providerId && m.id === currentConversation?.modelId,
      )}
      onChange={(value: GenerationSettings) => (conversationSettingsDraft = value)}
    />
    {#if conversationSettingsError}<p class="error" role="alert">
        {conversationSettingsError}
      </p>{/if}
    <div slot="footer" let:close>
      <button class="secondary" onclick={close}>Cancel</button>
      <button
        class="primary"
        disabled={savingConversationSettings}
        onclick={saveConversationSettings}>Save</button
      >
    </div>
  </Dialog>
{/if}
{#if movingConversation}<MoveConversationDialog
    conversation={movingConversation}
    {folders}
    onMove={moveConversation}
    onClose={() => (movingConversation = null)}
  />{/if}
{#if actionDialog}<ActionDialog
    title={actionDialog.title}
    description={actionDialog.description}
    confirmLabel={actionDialog.confirmLabel}
    destructive={actionDialog.destructive ?? false}
    inputLabel={actionDialog.inputLabel ?? null}
    initialValue={actionDialog.initialValue ?? ''}
    requiredPhrase={actionDialog.requiredPhrase ?? null}
    onDelete={actionDialog.onDelete
      ? () => {
          const next = actionDialog?.onDelete;
          answerAction(null);
          next?.();
        }
      : undefined}
    onCancel={() => answerAction(null)}
    onConfirm={(value) => answerAction(value)}
  />{/if}
