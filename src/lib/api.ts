import { invoke } from '@tauri-apps/api/core';
import { localUsagePeriod, type UsageScope } from './usage';
import { attachmentLimits } from './attachments';
import type {
  Assistant,
  AssistantInput,
  Attachment,
  Conversation,
  ConversationPatch,
  Folder,
  Message,
  Model,
  ProviderId,
  SendResult,
  Settings,
  StartChatInput,
  StartedChat,
  UsageSummary,
  OpenrouterSearchEngine,
  WebToolLimit,
  SearchResult,
  MessagePage,
  MessagePageInput,
  RequestMode,
} from './types';

export const api = {
  artifactExecutionAvailable: () => invoke<boolean>('artifact_execution_available'),
  settings: () => invoke<Settings>('get_settings'),
  saveSettings: (
    personalInstructions: string,
    monthlyBudget: number | null,
    openrouterKey: string | null,
    openaiKey: string | null,
    openrouterSearchEngine: OpenrouterSearchEngine = 'auto',
    maxWebToolCalls: WebToolLimit = 3,
  ) =>
    invoke<Settings>('save_settings', {
      personalInstructions,
      monthlyBudget,
      openrouterKey,
      openaiKey,
      openrouterSearchEngine,
      maxWebToolCalls,
    }),
  assistants: () => invoke<Assistant[]>('list_assistants'),
  saveAssistant: (input: AssistantInput) => invoke<Assistant>('save_assistant', { input }),
  deleteAssistant: (id: string) => invoke<void>('delete_assistant', { id }),
  deleteAssistantWithConversations: (id: string) =>
    invoke<void>('delete_assistant_with_conversations', { id }),
  folders: () => invoke<Folder[]>('list_folders'),
  saveFolder: (name: string, id: string | null = null) =>
    invoke<Folder>('save_folder', { name, id }),
  deleteFolder: (id: string) => invoke<void>('delete_folder', { id }),
  conversations: () => invoke<Conversation[]>('list_conversations'),
  beginOperation: () => invoke<string>('begin_chat_operation'),
  releaseOperation: (operationId: string) =>
    invoke<void>('release_chat_operation', { operationId }),
  startChat: (
    {
      preparationId,
      operationId,
      ...input
    }: StartChatInput & { preparationId: string; operationId: string },
    content: string,
    attachmentIds: string[] = [],
    requestModes: RequestMode[] = [],
  ) =>
    invoke<StartedChat>('start_chat', {
      preparationId,
      operationId,
      input,
      content,
      ...(attachmentIds.length ? { attachmentIds } : {}),
      ...(requestModes.length ? { requestModes } : {}),
    }),
  quickChatRoute: () => invoke<[ProviderId, string] | null>('quick_chat_route'),
  updateConversation: (id: string, patch: ConversationPatch) =>
    invoke<Conversation>('update_conversation', { id, patch }),
  deleteConversation: (id: string) => invoke<void>('delete_conversation', { id }),
  branch: (conversationId: string, messageId: string, editedContent?: string) =>
    invoke<Conversation>('branch_conversation', {
      conversationId,
      messageId,
      ...(editedContent !== undefined ? { editedContent } : {}),
    }),
  attachmentImage: (id: string, thumbnail = true) =>
    invoke<string>('attachment_image', { id, thumbnail }),
  discardAttachments: (ids: string[]) => invoke<void>('discard_attachments', { ids }),
  ingestAttachment,
  generationResult: (conversationId: string, messageId: string) =>
    invoke<{ message: Message; conversation: Conversation }>('generation_result', {
      conversationId,
      messageId,
    }),
  search: (query: string, archived = false, limit = 50, offset = 0) =>
    invoke<SearchResult[]>('search_conversations', { query, archived, limit, offset }),
  attachmentPreview: (id: string) => invoke<string>('attachment_preview', { id }),
  messages: (conversationId: string) => invoke<Message[]>('list_messages', { conversationId }),
  messagePage: (conversationId: string, input: MessagePageInput = {}) =>
    invoke<MessagePage>('message_page', { conversationId, input }),
  models: () => invoke<Model[]>('list_models'),
  refreshModels: (providerId: ProviderId) => invoke<Model[]>('refresh_models', { providerId }),
  usage: (scope: UsageScope, conversationId: string | null = null) =>
    invoke<UsageSummary>('usage_summary', {
      scope,
      conversationId,
      ...(scope === 'conversation' ? { since: null, until: null } : localUsagePeriod(scope)),
    }),
  send: (
    conversationId: string,
    content: string,
    retry = false,
    attachmentIds: string[] = [],
    requestModes: RequestMode[] = [],
    activitySurfaceId: string | undefined,
    operationId: string,
  ) =>
    invoke<SendResult>('send_chat', {
      conversationId,
      operationId,
      content,
      retry,
      ...(attachmentIds.length ? { attachmentIds } : {}),
      ...(requestModes.length ? { requestModes } : {}),
      ...(activitySurfaceId ? { activitySurfaceId } : {}),
    }),
  stop: (conversationId: string, operationId: string) =>
    invoke<void>('stop_chat', { conversationId, operationId }),
};

let androidPlatform: Promise<boolean> | undefined;
/** Bounded binary IPC on desktop. Android's bridge requires bounded base64,
 * rather than a whole-file JSON array or whole-file base64 copy. */
async function ingestAttachment(file: File): Promise<Attachment> {
  const android = await (androidPlatform ??= invoke<boolean>('attachment_platform'));
  const id = await invoke<string>('begin_attachment', { name: file.name, size: file.size });
  try {
    for (let offset = 0; offset < file.size; offset += attachmentLimits.chunkBytes) {
      const buffer = await file.slice(offset, offset + attachmentLimits.chunkBytes).arrayBuffer();
      if (android) {
        let binary = '';
        for (const byte of new Uint8Array(buffer)) binary += String.fromCharCode(byte);
        await invoke('append_attachment_base64', { id, data: btoa(binary) });
      } else await invoke('append_attachment', buffer, { headers: { 'x-attachment-id': id } });
    }
    return await invoke<Attachment>('finish_attachment', { id });
  } catch (error) {
    await invoke('abort_attachment', { id }).catch((cleanup) =>
      console.error('Attachment cleanup failed', cleanup),
    );
    throw new Error(`Could not ingest ${file.name}: ${errorText(error)}`);
  }
}
export const errorText = (error: unknown): string =>
  error instanceof Error ? error.message : String(error);
