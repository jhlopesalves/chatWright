import type { Model } from '../src/lib/types';

/** Synthetic catalogue records for offline UI and pure-function tests. */
export const explorerModel: Model = {
  providerId: 'openrouter',
  id: 'example/atlas',
  name: 'Example: Atlas',
  contextLength: 128000,
  promptPrice: '0.000001',
  completionPrice: '0.000004',
  supportedParameters: ['tools', 'reasoning', 'temperature'],
  reasoning: null,
  responsesCompatible: null,
  fetchedAt: '2026-11-08T12:00:00Z',
  metadata: {
    catalogueRevision: 1,
    description:
      'A synthetic text model for multilingual corpus analysis. Not a live model recommendation.',
    author: 'example',
    authorSource: 'model-id-namespace',
    canonicalSlug: 'example/atlas-v1',
    created: 1788220800,
    knowledgeCutoff: '2025-06-01',
    expirationDate: '2027-06-01',
    inputModalities: ['text', 'image', 'file'],
    outputModalities: ['text'],
    maxOutputTokens: 16000,
    tools: { supportsFunctions: true },
    web: { supportsTools: true, supportsWebSearch: true },
    pricing: {
      prompt: '0.000001',
      completion: '0.000004',
      request: '0.001',
      overrides: [
        {
          min_prompt_tokens: 200000,
          prompt: '0.000002',
          completion: '0.000008',
          utc_start: 900,
          utc_end: 1700,
        },
      ],
    },
    provenance: {
      kind: 'openrouter-api',
      confidence: 'provider-reported',
      sourceUrl: 'https://openrouter.ai/api/v1/models',
      fetchedAt: '2026-11-08T12:00:00Z',
    },
  },
};
export const explorerModels: Model[] = [
  explorerModel,
  {
    ...explorerModel,
    id: 'example/free',
    name: 'Example: Free text',
    contextLength: 32000,
    metadata: {
      description: 'Synthetic free token pricing fixture.',
      inputModalities: ['text'],
      outputModalities: ['text'],
      pricing: { prompt: '0', completion: '0' },
      created: 1785542400,
    },
    supportedParameters: [],
  },
  {
    ...explorerModel,
    id: 'example/unknown:free',
    name: 'Example: Unknown',
    contextLength: null,
    promptPrice: null,
    completionPrice: null,
    metadata: {},
    supportedParameters: [],
  },
  {
    ...explorerModel,
    providerId: 'openai',
    id: 'documented-direct',
    name: 'Documented Direct',
    responsesCompatible: true,
    metadata: {
      inputModalities: ['text'],
      pricing: { input: 2, output: 8 },
      provenance: { kind: 'openai-documentation', confidence: 'documented' },
    },
  },
  {
    ...explorerModel,
    providerId: 'openai',
    id: 'unverified-direct',
    name: 'Unverified Direct',
    responsesCompatible: null,
    metadata: {},
  },
  {
    ...explorerModel,
    id: 'example/image',
    name: 'Image generator',
    metadata: { inputModalities: ['text'], outputModalities: ['image'] },
  },
];
