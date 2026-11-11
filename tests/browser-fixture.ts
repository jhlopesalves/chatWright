import { historyPage } from './history-fixture';
import { explorerModel, explorerModels } from './model-explorer-fixtures';
import { showcase } from './desktop-showcase-fixtures';
import { markStartup } from '../src/lib/startup-performance';
/** Offline visual fixture: a separate Vite test entry, excluded from the app build.
 * Every provider/persistence action below is synthetic and costs nothing. */
import { mount } from 'svelte';
import App from '../src/App.svelte';
import { api } from '../src/lib/api';
import { applyAppearance, loadAppearance } from '../src/lib/appearance';
import { webMessage, webModel, webSettings, webConversation, webUsage } from './web-fixtures';
import type {
  Assistant,
  Attachment,
  Conversation,
  Message,
  Model,
  Settings,
  StreamEvent,
} from '../src/lib/types';
import 'katex/dist/katex.min.css';
import '../src/style.css';
import pdfUrl from './fixtures/preview.pdf?url';
import { surfaceFixtures } from './surface-fixtures';
import { explainerFixtures } from './explainer-fixtures';
import { visualLayoutFixtures } from './visual-layout-fixtures';
import type { RequestMode } from '../src/lib/types';
import { artifactQaMessages } from './artifact-fixtures';
import { visualFoundationsUsage } from './visual-foundations-fixtures';
const began = performance.now();
markStartup('modules-ready');
const query = new URLSearchParams(location.search);
const count = Number(query.get('count') ?? 20);
const rich = query.get('rich') === 'true';
const batchA = query.get('batch') === 'a';
const batchB = query.get('batch') === 'b';
const batchC = query.get('batch') === 'c';
const batchC1 = query.get('batch') === 'c1';
const visualLayout = query.get('batch') === 'layout';
const artifactBatch = query.get('batch') === 'artifact';
const long = query.get('long') === 'true';
const mixed = query.get('mixed') === 'true';
const populatedNavigation = query.get('navigation') === 'populated';
const emptyNavigation = query.get('navigation') === 'empty';
const historyNavigation = query.get('navigation') === 'history';
const personalNavigation = query.get('navigation') === 'personal';
const longLabels = query.get('labels') === 'long';
const theme = query.get('theme') as 'light' | 'dark' | 'system' | null;
const usageFixture = query.has('usage')
  ? visualFoundationsUsage(query.get('usage') === 'long' ? 18 : 2)
  : webUsage;
applyAppearance({ ...loadAppearance(), ...(theme ? { theme } : {}) });
if (theme)
  localStorage.setItem(
    'personal-chat-appearance-v1',
    JSON.stringify({ ...loadAppearance(), theme }),
  );
const callbacks = new Map<number, (event: { payload: StreamEvent }) => void>();
let callbackId = 0;
const bridge = window as unknown as {
  __TAURI_INTERNALS__: {
    transformCallback: (callback: (event: { payload: StreamEvent }) => void) => number;
    unregisterCallback: (id: number) => void;
    invoke: (command: string, args: Record<string, unknown>) => Promise<unknown>;
  };
  __TAURI_EVENT_PLUGIN_INTERNALS__: {
    unregisterListener: (event: string, id: number) => void;
  };
};
bridge.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
  unregisterListener: (_event, id) => {
    callbacks.delete(id);
  },
};
bridge.__TAURI_INTERNALS__ = {
  transformCallback: (callback) => {
    callbacks.set(++callbackId, callback);
    return callbackId;
  },
  unregisterCallback: (id) => {
    callbacks.delete(id);
  },
  invoke: async (command) => {
    if (command === 'plugin:event|listen') return callbackId;
    if (command === 'plugin:event|unlisten') return null;
    if (command === 'plugin:opener|open_url') return null;
    throw new Error(`Unmocked native command ${command}`);
  },
};
const image =
  'data:image/svg+xml,' +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="640" height="400"><rect width="640" height="400" fill="#dce8ed"/><path d="M50 330L160 210 260 280 400 110 590 330" fill="none" stroke="#32618f" stroke-width="7"/><text x="40" y="50" font-size="25" fill="#252a31">Residual pattern · synthetic fixture</text></svg>',
  );
const attachments: Attachment[] = [
  {
    id: 'image',
    originalName: 'residuals.png',
    kind: 'image',
    mimeType: 'image/png',
    sizeBytes: 16384,
    sha256: 'fixture',
    createdAt: '2026-10-07',
  },
  {
    id: 'notes',
    originalName: 'analysis.md',
    kind: 'text',
    mimeType: 'text/markdown',
    sizeBytes: 256,
    sha256: 'fixture',
    createdAt: '2026-10-07',
  },
  {
    id: 'pdf',
    originalName: 'paper.pdf',
    kind: 'pdf',
    mimeType: 'application/pdf',
    sizeBytes: 512,
    sha256: 'fixture',
    createdAt: '2026-10-07',
  },
];
let conversations: Conversation[] = [
  { ...webConversation, title: 'Technical conversation', webMode: 'auto' },
  { ...webConversation, id: 'other', title: 'Another conversation', webMode: 'off' },
  {
    ...webConversation,
    id: 'branch',
    title: 'Independent branch',
    branchedFromConversationId: webConversation.id,
    branchedFromMessageId: 'm-5',
  },
];
if (longLabels)
  conversations[0].title =
    'A careful comparison of corpus sampling, annotation decisions and uncertainty across several unusually long research conversations';
if (populatedNavigation) {
  conversations[0].assistantId = 'assistant-0';
  conversations[0].folderId = 'f';
  conversations[1].pinned = true;
}
if (emptyNavigation) conversations = [];
if (historyNavigation) {
  conversations[0].updatedAt = new Date().toISOString();
  conversations.push(
    ...Array.from({ length: 19 }, (_, i) => ({
      ...webConversation,
      id: `history-${i}`,
      title: i >= 17 ? `Archived research ${i - 16}` : `Research conversation ${i + 1}`,
      assistantId: i === 1 ? 'assistant-1' : null,
      archived: i >= 17,
      updatedAt: new Date(
        Date.now() - (i < 4 ? i : i < 10 ? i + 2 : i + 25) * 86_400_000,
      ).toISOString(),
    })),
  );
}
const fixtureAssistants: Assistant[] =
  populatedNavigation || historyNavigation || personalNavigation
    ? Array.from({ length: populatedNavigation ? 12 : historyNavigation ? 2 : 1 }, (_, i) => ({
        id: `assistant-${i}`,
        name: populatedNavigation
          ? i === 0
            ? 'Corpus linguistics and statistical modelling'
            : `Research assistant ${i + 1}`
          : i === 0
            ? 'Personal'
            : 'Corpus research',
        description: 'Synthetic visual fixture',
        avatar: '',
        instructions: '',
        providerId: 'openrouter',
        modelId: webModel.id,
        generationSettings: {},
        createdAt: '2026-10-07',
        updatedAt: '2026-10-07',
      }))
    : [];
const technical =
  String.raw`## Regression and uncertainty

The least-squares estimate is \(\hat\beta=(X^TX)^{-1}X^Ty\). The uncertainty depends on the design matrix and the error assumptions.

> The model assumptions determine which interpretation of uncertainty is justified.

\[\operatorname{Var}(\hat\beta)=\sigma^2(X^TX)^{-1}\]

| Quantity | Interpretation |
| --- | --- |
| Residual | Observed minus fitted |
| Standard error | Uncertainty under the model |

` +
  '```python\nimport numpy as np\nbeta, *_ = np.linalg.lstsq(X, y, rcond=None)\nresiduals = y - X @ beta\n```\n\n' +
  'Check independence, the conditional mean and the variance assumptions before making inferential claims. '.repeat(
    4,
  );
const technicalWeb = {
  ...webMessage.web!,
  citations: [
    {
      sourceId: 's1',
      startIndex: technical.indexOf('The least-squares'),
      endIndex: technical.indexOf('\n\n', technical.indexOf('The least-squares')),
      position: 0,
      indexUnit: 'unicode-scalar' as const,
    },
  ],
};
const visualAttachments = rich
  ? [
      ...attachments,
      ...Array.from({ length: 3 }, (_, i) => ({
        ...attachments[0],
        id: `image-${i}`,
        originalName: `diagnostic-${i + 1}.png`,
      })),
    ]
  : attachments;
const longAnswer =
  technical.repeat(36) +
  String.raw`

\[\operatorname{Cov}(\widehat\beta)=\sigma^2\begin{pmatrix}
 x_{11}&x_{12}&x_{13}&x_{14}&x_{15}&x_{16}&x_{17}&x_{18}&x_{19}&x_{1,10}&x_{1,11}&x_{1,12}\\
 x_{21}&x_{22}&x_{23}&x_{24}&x_{25}&x_{26}&x_{27}&x_{28}&x_{29}&x_{2,10}&x_{2,11}&x_{2,12}
\end{pmatrix}^{-1}\]
`;
const fixture = Array.from({ length: count }, (_, i): Message => ({
  ...webMessage,
  id: `m-${i}`,
  role: i % 2 === 0 ? 'user' : 'assistant',
  content:
    i % 2 === 0
      ? `Explain the assumptions for turn ${i + 1}. Include code and \\(\\hat\\beta\\).`
      : long && i === count - 1
        ? longAnswer
        : technical,
  createdAt: new Date(Date.UTC(2026, 9, 5 + Math.floor(i / 10), 12, i)).toISOString(),
  attachments: i === count - 2 ? visualAttachments : [],
  web: i % 2 === 0 ? null : technicalWeb,
}));
if (batchA && fixture.length >= 2) {
  fixture[0].content = 'Build a small counter prototype.';
  fixture[0].attachments = [attachments[0]];
  fixture[1].web = null;
  fixture[1].content = [
    'A local counter prototype.',
    '```html\n<main><h1>Counter</h1><button id="increment">Increment</button><output id="count">0</output></main>\n```',
    '```css\nbody { font-family: system-ui; margin: 24px; color: #202124; background: #fff; } button { padding: 10px; margin-right: 12px; } output { font-size: 24px; }\n```',
    '```js\nlet count = 0; document.querySelector("#increment").addEventListener("click", () => { document.querySelector("#count").textContent = String(++count); console.log("count", count); }); console.info("ready");\n```',
  ].join('\n\n');
  if (fixture.length >= 4) {
    fixture[2].content = 'Build another document.';
    fixture[2].attachments = [];
    fixture[3].web = null;
    fixture[3].content =
      '```html\n<h1>Second Artifact</h1><script>console.log("second")</script>\n```';
  }
}
if (artifactBatch) {
  // Authored runtime-QA Artifacts only; these are never model templates.
  fixture.splice(
    0,
    fixture.length,
    ...Object.entries(artifactQaMessages).flatMap(([key, content], index) => [
      {
        ...webMessage,
        id: `artifact-prompt-${key}`,
        role: 'user' as const,
        content: 'Show it moving and let me manipulate it.',
        requestModes: ['visual'] as RequestMode[],
        attachments: [],
        web: null,
        createdAt: new Date(Date.UTC(2026, 10, 2, 12, index * 2)).toISOString(),
      },
      {
        ...webMessage,
        id: `artifact-${key}`,
        content,
        attachments: [],
        web: null,
        createdAt: new Date(Date.UTC(2026, 10, 2, 12, index * 2 + 1)).toISOString(),
      },
    ]),
  );
}
if (batchB && fixture.length >= 2) {
  const office: Attachment[] = (['document', 'spreadsheet', 'presentation'] as const).map(
    (kind, index) => ({
      id: `office-${index}`,
      originalName: ['report.docx', 'survey.xlsx', 'deck.pptx'][index],
      kind,
      mimeType: 'application/octet-stream',
      sizeBytes: 1024,
      sha256: 'fixture',
      createdAt: '2026-11-01',
    }),
  );
  attachments.push(...office);
  fixture[0].attachments = office;
  fixture[0].content = 'Compare the locally extracted files.';
  fixture[1].web = null;
  fixture[1].content = 'The final answer contains no internal tool calls.';
  fixture[1].toolRuns = [
    {
      id: 'run',
      callId: 'call',
      toolName: 'test_echo',
      arguments: { text: 'Exact <script>inert</script>' },
      result: { echo: 'Exact <script>inert</script>' },
      status: 'complete',
      sequence: 0,
      providerRequestId: 'tool-request',
      startedAt: '2026-11-01',
      finishedAt: '2026-11-01',
      error: null,
    },
  ];
}
if (mixed && fixture.length) {
  const message = fixture[fixture.length - 1];
  Object.assign(message, {
    costSource: 'mixed-accounted',
    costUsd: 0.0314,
    estimatedCostUsd: 0.004,
    web: {
      ...technicalWeb,
      cost: {
        ...technicalWeb.cost,
        includedInReportedTotal: false,
        estimatedCostUsd: 0.004,
        unknown: true,
        costSource: 'local-estimate',
      },
    },
  });
}
if (batchC || batchC1 || visualLayout) {
  const roleDiagram: (typeof surfaceFixtures)[number] = {
    id: 'role-diagram',
    messageId: 'role-diagram-message',
    createdAt: '2026-11-02',
    sequence: 0,
    kind: 'diagram',
    payload: {
      type: 'hierarchy',
      title: 'Semantic diagram · compiler',
      nodes: [
        { id: 'parser', label: 'Parser', role: 'source' },
        { id: 'ast', label: 'AST', role: 'active' },
        { id: 'compiler', label: 'Compiler', role: 'target' },
      ],
      edges: [
        { from: 'parser', to: 'ast', role: 'source' },
        { from: 'parser', to: 'compiler', role: 'target' },
      ],
    },
  };
  const selectedFixtures = visualLayout
    ? [...visualLayoutFixtures, ...explainerFixtures, ...surfaceFixtures]
    : batchC1
      ? [...explainerFixtures, roleDiagram]
      : surfaceFixtures;
  if (batchC1 && query.get('sequence') === 'long') {
    const surface = selectedFixtures[0];
    if (
      surface.kind === 'explainer' &&
      !('invalid' in surface) &&
      surface.payload.type === 'sequence'
    ) {
      selectedFixtures[0] = {
        ...surface,
        payload: {
          ...surface.payload,
          items: Array.from({ length: 60 }, (_, i) => ({
            id: `item-${i}`,
            label: String(i * 10),
            indexLabel: String(i),
            detail: `Value at index ${i}`,
          })),
          steps: [0, 59].map((i) => ({
            title: `Inspect index ${i}`,
            explanation: 'A large sequence scrolls only within its own visual surface.',
            itemOverrides: [{ id: `item-${i}`, role: 'active' }],
            pointers: [{ label: 'cursor', targetId: `item-${i}`, role: 'active' }],
            ranges: [],
          })),
        },
      };
    }
  }

  fixture.splice(
    0,
    fixture.length,
    ...selectedFixtures.flatMap((surface, index) => [
      {
        ...webMessage,
        id: `surface-prompt-${index}`,
        role: 'user' as const,
        content:
          index === 0
            ? batchC1
              ? 'Teach me indexing, slicing and iteration over [10,20,30,40,50] visually and interactively.'
              : 'Explain with native visuals and a checkpoint.'
            : 'Continue.',
        requestModes: ['study', 'visual'] as RequestMode[],
        attachments: [],
        web: null,
      },
      {
        ...webMessage,
        id: surface.messageId,
        content: 'The structured response below uses the supplied data.',
        surfaces: [surface],
        attachments: [],
        web: null,
      },
    ]),
  );
}
const histories = new Map<string, Message[]>([
  [webConversation.id, fixture],
  ['other', []],
  [
    'branch',
    fixture.slice(0, 6).map((m) => ({
      ...m,
      conversationId: 'branch',
      historyCopy: true,
      provenance: 'branch_copy' as const,
      usageLocal: false,
    })),
  ],
]);
if (query.has('showcase')) {
  conversations = showcase.conversations.map((chat) => ({ ...chat }));
  fixtureAssistants.splice(0, fixtureAssistants.length, ...showcase.assistants);
  for (const chat of conversations)
    histories.set(
      chat.id,
      showcase.messages.filter((message) => message.conversationId === chat.id),
    );
}
for (const conversation of conversations) {
  if (!histories.has(conversation.id))
    histories.set(conversation.id, [
      {
        ...webMessage,
        id: `${conversation.id}-prompt`,
        conversationId: conversation.id,
        role: 'user',
        content: 'A saved research prompt with searchable assumptions.',
        web: null,
      },
    ]);
}
function emit(event: StreamEvent) {
  for (const callback of callbacks.values()) callback({ payload: event });
}
let active: {
  conversationId: string;
  operationId: string;
  message: Message;
  timer: ReturnType<typeof setInterval>;
} | null = null;
const operationPermits = new Set<string>();
function claimOperation(id: string) {
  if (!operationPermits.delete(id)) throw new Error('Cancelled');
}
const fixtureModels: Model[] = [
  {
    ...webModel,
    name: longLabels
      ? 'Anthropic: Claude example with an unusually long model name and extended context'
      : webModel.name,
  },
  {
    ...webModel,
    providerId: 'openai' as const,
    id: 'gpt-6.1-sol',
    name: 'GPT-6.1 Sol',
    responsesCompatible: true,
  },
];
if (query.get('privacy') === 'true')
  fixtureModels.push({ ...webModel, id: 'second-router', name: 'Second router model' });
if (query.get('catalogue') === 'full') {
  for (const model of fixtureModels) {
    model.metadata = {
      ...model.metadata,
      pricing: { prompt: '0.000002', completion: '0.00001', input: 2, output: 10 },
    };
  }
  fixtureModels.push(
    ...Array.from({ length: 16 }, (_, index): Model => ({
      ...fixtureModels[index % 2],
      id: `fixture-model-${index}`,
      name: `Research model ${index + 1} with extended context`,
    })),
    { ...fixtureModels[1], id: 'fixture-unverified', responsesCompatible: false },
  );
}
if (query.get('explorer') === 'full') fixtureModels.push(...explorerModels);
if (query.has('showcase')) fixtureModels.splice(0, fixtureModels.length, ...showcase.models);
if (query.get('explorer') === 'empty') fixtureModels.length = 0;
if (query.get('explorer') === 'missing')
  fixtureModels.splice(0, fixtureModels.length, {
    ...webModel,
    metadata: { catalogueRevision: 1 },
    contextLength: null,
  });
if (query.get('explorer') === 'stress')
  fixtureModels.push({
    ...explorerModel,
    id: 'example/' + 'long-model-identifier-'.repeat(20),
    name: 'Example: A research model with a deliberately long name across several lines '
      .repeat(3)
      .trim(),
    metadata: {
      ...explorerModel.metadata,
      description:
        'A synthetic description covering multilingual analysis, technical writing and reproducible research. '.repeat(
          15,
        ) +
        '\n\n' +
        'UnbrokenDescription'.repeat(25),
    },
  });
const catalogueAttempts = new Map<string, number>();
let fixtureSettings: Settings = {
  ...webSettings,
  hasOpenaiKey: !['openai', 'all'].includes(query.get('unconfigured') ?? ''),
  hasOpenrouterKey: !['openrouter', 'all'].includes(query.get('unconfigured') ?? ''),
  ...(query.get('budget') === 'zero' ? { monthlyBudget: 0 } : {}),
};
const updates = {
  artifactExecutionAvailable: async () => true,
  settings: async () => ({ ...fixtureSettings }),
  saveSettings: async (
    personalInstructions,
    monthlyBudget,
    openrouterKey,
    openaiKey,
    openrouterSearchEngine,
    maxWebToolCalls,
  ) => {
    fixtureSettings = {
      personalInstructions,
      monthlyBudget,
      hasOpenrouterKey: openrouterKey === null ? fixtureSettings.hasOpenrouterKey : !!openrouterKey,
      hasOpenaiKey: openaiKey === null ? fixtureSettings.hasOpenaiKey : !!openaiKey,
      openrouterSearchEngine,
      maxWebToolCalls,
    };
    return { ...fixtureSettings };
  },
  assistants: async () => fixtureAssistants,
  saveAssistant: async (input) => {
    const index = fixtureAssistants.findIndex((assistant) => assistant.id === input.id);
    const saved: Assistant = {
      ...input,
      id: input.id ?? crypto.randomUUID(),
      createdAt: fixtureAssistants[index]?.createdAt ?? new Date().toISOString(),
      updatedAt: new Date().toISOString(),
    };
    if (index < 0) fixtureAssistants.push(saved);
    else fixtureAssistants[index] = saved;
    return saved;
  },
  folders: async () =>
    query.has('showcase')
      ? showcase.folders
      : emptyNavigation || personalNavigation
        ? []
        : populatedNavigation
          ? Array.from({ length: 18 }, (_, i) => ({
              id: i === 0 ? 'f' : `folder-${i}`,
              name:
                i === 0
                  ? 'Longitudinal corpus annotation and analysis'
                  : `Research folder ${i + 1}`,
              createdAt: '2026-10-07',
            }))
          : [{ id: 'f', name: 'Research', createdAt: '2026-10-07' }],
  models: async () => fixtureModels,
  quickChatRoute: async () => ['openrouter', webModel.id] as ['openrouter', string],
  conversations: async () => [...conversations],
  messagePage: async (id: string, input = {}) => historyPage(histories.get(id) ?? [], input),
  usage: async () => usageFixture,
  refreshModels: async (providerId) => {
    const attempts = catalogueAttempts.get(providerId) ?? 0;
    catalogueAttempts.set(providerId, attempts + 1);
    if (query.get('refresh') === 'fail-once' && attempts === 0)
      throw new Error('Offline synthetic provider');
    return fixtureModels.filter((model) => model.providerId === providerId);
  },
  generationResult: async (id: string, messageId: string) => ({
    conversation: conversations.find((c) => c.id === id)!,
    message: histories.get(id)!.find((m) => m.id === messageId)!,
  }),
  attachmentImage: async () => image,
  attachmentPreview: async (id: string) => {
    if (id.startsWith('office-'))
      return (
        '# Persisted extracted contents\n\nExact <script>inert</script>\n' +
        'Complete extraction. '.repeat(4000)
      );
    if (id === 'pdf') {
      const bytes = new Uint8Array(await (await fetch(pdfUrl)).arrayBuffer());
      return btoa(String.fromCharCode(...bytes));
    }
    return '# Local analysis notes\n\n- Independent errors\n- Inspect the residuals\n\n\\[y=X\\beta+\\epsilon\\]';
  },
  branch: async (id: string, messageId: string, editedContent?: string) => {
    const original = conversations.find((c) => c.id === id)!;
    const conversation = {
      ...original,
      id: crypto.randomUUID(),
      title: `${original.title} (branch)`,
      branchedFromConversationId: id,
      branchedFromMessageId: messageId,
    };
    const history = histories.get(id)!;
    const boundary = history.findIndex((m) => m.id === messageId);
    histories.set(
      conversation.id,
      history.slice(0, boundary + (editedContent === undefined ? 1 : 0)).map((m) => ({
        ...m,
        id: crypto.randomUUID(),
        conversationId: conversation.id,
        historyCopy: true,
        provenance: 'branch_copy' as const,
        usageLocal: false,
      })),
    );
    if (editedContent !== undefined)
      histories.get(conversation.id)!.push({
        ...history[boundary],
        id: crypto.randomUUID(),
        conversationId: conversation.id,
        content: editedContent,
        historyCopy: false,
      });
    conversations.unshift(conversation);
    return conversation;
  },
  updateConversation: async (id: string, patch: Partial<Conversation>) => {
    conversations = conversations.map((c) => (c.id === id ? { ...c, ...patch } : c));
    return conversations.find((c) => c.id === id)!;
  },
  deleteConversation: async (id: string) => {
    conversations = conversations.filter((conversation) => conversation.id !== id);
    histories.delete(id);
  },
  ingestAttachment: async (file: File) => {
    const stored: Attachment = {
      ...attachments[1],
      id: crypto.randomUUID(),
      originalName: file.name,
      mimeType: file.type,
      sizeBytes: file.size,
      kind: file.type.startsWith('image/')
        ? 'image'
        : file.type === 'application/pdf'
          ? 'pdf'
          : 'text',
    };
    attachments.push(stored);
    return stored;
  },
  discardAttachments: async () => {},
  beginOperation: async () => {
    const id = crypto.randomUUID();
    operationPermits.add(id);
    return id;
  },
  releaseOperation: async (id: string) => {
    operationPermits.delete(id);
  },
  startChat: async (
    input: Partial<Conversation> & { operationId: string },
    content: string,
    _attachmentIds: string[] = [],
    requestModes: RequestMode[] = [],
  ) => {
    claimOperation(input.operationId);
    const conversation = {
      ...webConversation,
      ...input,
      id: crypto.randomUUID(),
      title: content.slice(0, 50),
    };
    const user = {
      ...webMessage,
      id: crypto.randomUUID(),
      conversationId: conversation.id,
      role: 'user' as const,
      content,
      requestModes,
      web: null,
    };
    conversations.unshift(conversation);
    histories.set(conversation.id, [user]);
    return { conversation, user };
  },
  send: async (
    id: string,
    content: string,
    retry = false,
    attachmentIds: string[] = [],
    requestModes: RequestMode[] = [],
    activitySurfaceId?: string,
    operationId?: string,
  ) => {
    claimOperation(operationId!);
    const user = retry
      ? null
      : {
          ...webMessage,
          id: crypto.randomUUID(),
          conversationId: id,
          role: 'user' as const,
          content,
          requestModes,
          studyResponse: !!activitySurfaceId,
          attachments: attachmentIds.map((id) => attachments.find((a) => a.id === id)!),
          web: null,
        };
    const assistant = {
      ...webMessage,
      id: crypto.randomUUID(),
      conversationId: id,
      content: '',
      status: 'partial' as const,
      web: null,
    };
    histories.set(id, [...(histories.get(id) ?? []), ...(user ? [user] : []), assistant]);
    let position = 0;
    const timer = setInterval(() => {
      if (position < technical.length) {
        const delta = technical.slice(position, position + 24);
        position += 24;
        assistant.content += delta;
        emit({
          conversationId: id,
          messageId: assistant.id,
          delta,
          done: false,
          error: null,
          webStatus: position < 384 ? 'searching' : null,
        });
      } else {
        clearInterval(timer);
        histories.set(
          id,
          histories
            .get(id)!
            .map((m) =>
              m.id === assistant.id ? { ...assistant, status: 'complete', web: technicalWeb } : m,
            ),
        );
        emit({ conversationId: id, messageId: assistant.id, delta: '', done: true, error: null });
        active = null;
      }
    }, 100);
    active = { conversationId: id, operationId: operationId!, message: assistant, timer };
    return { user, assistant };
  },
  stop: async (id: string, operationId: string) => {
    operationPermits.delete(operationId);
    if (active?.conversationId === id && active.operationId === operationId) {
      clearInterval(active.timer);
      active.message.error = 'Stopped by user';
      emit({
        conversationId: id,
        messageId: active.message.id,
        delta: '',
        done: true,
        error: 'Stopped by user',
      });
      active = null;
    }
  },
  search: async (text: string, archived = false) =>
    [...histories]
      .filter(
        ([id]) =>
          conversations.find((conversation) => conversation.id === id)?.archived === archived,
      )
      .flatMap(([id, messages]) =>
        messages
          .filter((m) => m.content.toLowerCase().includes(text.toLowerCase()))
          .slice(0, 10)
          .map((m) => ({
            conversationId: id,
            messageId: m.id,
            title: conversations.find((c) => c.id === id)!.title,
            snippet: m.content.slice(0, 160),
            category: 'message' as const,
            createdAt: m.createdAt,
          })),
      ),
} satisfies Partial<typeof api>;
Object.assign(api, updates);
const root = document.getElementById('app')!;
const observer = new MutationObserver(() => {
  if (!root.dataset.qaShellMs && root.querySelector('.app-shell'))
    root.dataset.qaShellMs = (performance.now() - began).toFixed(1);
  if (
    !root.dataset.qaHistoryMs &&
    root.querySelector('.chat-scroll[aria-busy="false"]') &&
    root.querySelectorAll('[data-message-id]').length >= Math.min(count, 120)
  ) {
    root.dataset.qaHistoryMs = (performance.now() - began).toFixed(1);
    root.dataset.qaElements = String(root.querySelectorAll('*').length);
    root.dataset.qaMounted = String(root.querySelectorAll('[data-message-id]').length);
    observer.disconnect();
  }
});
observer.observe(root, {
  childList: true,
  subtree: true,
  attributes: true,
  attributeFilter: ['aria-busy'],
});
mount(App, { target: root });
