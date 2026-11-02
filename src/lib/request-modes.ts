import type { Model, RequestMode } from './types';
export const supportsModes = (model: Model | undefined): boolean =>
  model?.metadata?.tools?.supportsFunctions === true;
export const modeCompatibilityError = (model: Model | undefined, modes: RequestMode[]): string =>
  modes.length && !supportsModes(model)
    ? 'Study and Visual require a model with verified tool support.'
    : '';
