/** Pending workspaces remain active session state, never persistent navigation. */
export function isPersistedConversationId(id: string): boolean {
  return !id.startsWith('pending:');
}
