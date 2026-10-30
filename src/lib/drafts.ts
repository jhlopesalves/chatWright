import { releaseDraft, type DraftAttachment } from './attachments';

/** Session-only drafts. Object URLs are owned here and released on discard,
 * successful persistence or unmount, never on ordinary navigation. */
export class DraftStore {
  readonly texts = new Map<string, string>();
  readonly attachments = new Map<string, DraftAttachment[]>();
  remember(id: string, text: string, attachments: DraftAttachment[]) {
    this.texts.set(id, text);
    this.attachments.set(id, attachments);
  }
  /** Consume only the submitted snapshot; edits made before acknowledgement
   * remain the next draft, with their own object URLs. */
  consumeSent(id: string, text: string, files: DraftAttachment[]) {
    const saved = this.texts.get(id) ?? '';
    const sentIds = new Set(files.map((file) => file.id));
    const remaining = (this.attachments.get(id) ?? []).filter((file) => !sentIds.has(file.id));
    this.remember(id, saved === text ? '' : saved, remaining);
    releaseDraft(files);
    return { text: this.texts.get(id) ?? '', attachments: remaining };
  }
  delete(id: string) {
    releaseDraft(this.attachments.get(id) ?? []);
    this.texts.delete(id);
    this.attachments.delete(id);
  }
  dispose() {
    for (const id of this.attachments.keys()) this.delete(id);
  }
}
