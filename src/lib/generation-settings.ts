import type { GenerationSettings, Model, ModelControls } from './types';

/** Interpret only controls that the provider metadata or existing cache can justify. */
export function controlsForModel(model: Model | undefined): ModelControls {
  if (!model || (model.providerId === 'openai' && model.responsesCompatible !== true)) return {};
  const supplied = model.metadata?.controls;
  if (supplied) {
    return {
      ...supplied,
      reasoningEfforts: supplied.reasoningMandatory
        ? supplied.reasoningEfforts?.filter((effort) => effort !== 'none')
        : supplied.reasoningEfforts,
      reasoningTokenBudget: model.reasoning?.supports_max_tokens === true,
    };
  }
  const supports = (key: string) => model.supportedParameters.includes(key);
  return {
    temperature: supports('temperature') ? { min: 0, max: 2 } : null,
    topP: supports('top_p') ? { min: 0, max: 1 } : null,
    maxOutput: supports('max_completion_tokens') || supports('max_tokens'),
    reasoningEfforts:
      model.reasoning?.supported_efforts?.filter(
        (effort) => !(model.reasoning?.mandatory && effort === 'none'),
      ) ?? null,
    reasoningMandatory: model.reasoning?.mandatory,
    reasoningTokenBudget: model.reasoning?.supports_max_tokens === true,
    samplingRequiresNone: model.reasoning?.sampling_requires_none,
  };
}

export function normaliseSettings(
  settings: GenerationSettings,
  model: Model | undefined,
): GenerationSettings {
  const controls = controlsForModel(model);
  const next: GenerationSettings = {};
  const effort = settings.reasoning?.effort;
  if (effort && controls.reasoningEfforts?.includes(effort)) next.reasoning = { effort };
  else if (
    settings.reasoning?.max_tokens &&
    Number.isInteger(settings.reasoning.max_tokens) &&
    settings.reasoning.max_tokens > 0 &&
    controls.reasoningTokenBudget
  )
    next.reasoning = { max_tokens: settings.reasoning.max_tokens };
  const sampling = !controls.samplingRequiresNone || next.reasoning?.effort === 'none';
  if (
    sampling &&
    controls.temperature &&
    settings.temperature !== undefined &&
    Number.isFinite(settings.temperature) &&
    settings.temperature >= controls.temperature.min &&
    settings.temperature <= controls.temperature.max
  )
    next.temperature = settings.temperature;
  if (
    sampling &&
    controls.topP &&
    settings.top_p !== undefined &&
    Number.isFinite(settings.top_p) &&
    settings.top_p >= controls.topP.min &&
    settings.top_p <= controls.topP.max
  )
    next.top_p = settings.top_p;
  if (
    controls.maxOutput &&
    settings.max_completion_tokens !== undefined &&
    Number.isInteger(settings.max_completion_tokens) &&
    settings.max_completion_tokens > 0 &&
    (model?.metadata?.maxOutputTokens == null ||
      settings.max_completion_tokens <= model.metadata.maxOutputTokens)
  )
    next.max_completion_tokens = settings.max_completion_tokens;
  return next;
}

/** Remove settings hidden by the old model before applying the new model's controls. */
export function normaliseModelChange(
  settings: GenerationSettings,
  previousModel: Model | undefined,
  nextModel: Model | undefined,
): GenerationSettings {
  return normaliseSettings(normaliseSettings(settings, previousModel), nextModel);
}
