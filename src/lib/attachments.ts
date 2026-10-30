import limits from './attachment-limits.json';
import type { Attachment, AttachmentKind, Message, Model } from './types';
export { limits as attachmentLimits };

export interface DraftAttachment {
  id: string;
  file: File;
  kind: AttachmentKind;
  previewUrl: string | null;
}

const types: Record<string, { kind: AttachmentKind; mime: string[] }> = {
  txt: { kind: 'text', mime: ['text/plain'] },
  md: { kind: 'text', mime: ['text/markdown', 'text/plain', 'text/x-markdown'] },
  markdown: { kind: 'text', mime: ['text/markdown', 'text/plain', 'text/x-markdown'] },
  pdf: { kind: 'pdf', mime: ['application/pdf'] },
  png: { kind: 'image', mime: ['image/png'] },
  jpg: { kind: 'image', mime: ['image/jpeg'] },
  jpeg: { kind: 'image', mime: ['image/jpeg'] },
  webp: { kind: 'image', mime: ['image/webp'] },
  gif: { kind: 'image', mime: ['image/gif'] },
};
export const attachmentAccept =
  '.pdf,.txt,.md,.markdown,.png,.jpg,.jpeg,.webp,.gif,application/pdf,text/plain,text/markdown,image/png,image/jpeg,image/webp,image/gif';

export function fileSize(bytes: number): string {
  return bytes < 1024
    ? `${bytes} B`
    : bytes < 1024 * 1024
      ? `${(bytes / 1024).toFixed(1)} KiB`
      : `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}

/** Validate the whole selection before creating URLs or changing the draft. */
export function selectAttachments(current: DraftAttachment[], files: File[]): DraftAttachment[] {
  if (current.length + files.length > limits.maxCount)
    throw new Error('Too many attachments (maximum 8 per message).');
  if (
    current.reduce((total, a) => total + a.file.size, 0) +
      files.reduce((total, f) => total + f.size, 0) >
    limits.maxCombinedBytes
  )
    throw new Error('Attachments exceed the 20 MiB combined limit.');
  const validated = files.map((file) => {
    const type = types[file.name.split('.').at(-1)?.toLowerCase() ?? ''];
    if (
      !type ||
      (file.type && file.type !== 'application/octet-stream' && !type.mime.includes(file.type))
    )
      throw new Error(
        `${file.name}: unsupported extension or file type. Use PDF, TXT, Markdown, PNG, JPEG, WEBP or non-animated GIF.`,
      );
    if (file.size > limits.maxFileBytes)
      throw new Error(`${file.name} exceeds the 10 MiB attachment limit.`);
    if (type.kind === 'text' && file.size > limits.maxTextBytes)
      throw new Error(`${file.name} exceeds the 256 KiB text attachment limit.`);
    return { file, kind: type.kind };
  });
  return [
    ...current,
    ...validated.map(({ file, kind }) => ({
      id: crypto.randomUUID(),
      file,
      kind,
      previewUrl: kind === 'image' ? URL.createObjectURL(file) : null,
    })),
  ];
}

export function releaseDraft(files: DraftAttachment[]): void {
  for (const attachment of files)
    if (attachment.previewUrl) URL.revokeObjectURL(attachment.previewUrl);
}

export function requiredAttachments(
  history: Message[],
  draft: DraftAttachment[] = [],
): Pick<Attachment, 'kind' | 'originalName'>[] {
  return [
    ...history
      .filter((m) => m.role === 'user' || m.status === 'complete')
      .flatMap((m) => m.attachments ?? []),
    ...draft.map((a) => ({ kind: a.kind, originalName: a.file.name })),
  ];
}

/** File capability describes native input; OpenRouter also has an explicit free PDF route. */
export function compatibilityError(
  model: Model | undefined,
  attachments: Pick<Attachment, 'kind' | 'originalName'>[],
  providerId?: string,
): string {
  for (const attachment of attachments) {
    if (
      attachment.kind === 'text' ||
      (attachment.kind === 'pdf' && (model?.providerId ?? providerId) === 'openrouter')
    )
      continue;
    const modality = attachment.kind === 'image' ? 'image' : 'file';
    const inputs = model?.metadata?.inputModalities;
    if (!inputs?.includes(modality))
      return `This conversation contains ${modality} input (${attachment.originalName}), but the selected model's ${modality}-input capability is ${inputs ? 'unsupported' : 'not verified'}. Choose a compatible model.`;
  }
  return '';
}

export function inputDescription(model: Model): string {
  const inputs = model.metadata?.inputModalities;
  return inputs
    ? `Inputs: ${inputs
        .filter((input) => ['text', 'image', 'file'].includes(input))
        .map((input) => input[0].toUpperCase() + input.slice(1))
        .join(' · ')}`
    : 'Rich input capabilities unverified';
}
