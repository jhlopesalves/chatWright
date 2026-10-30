import { afterEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, within } from '@testing-library/svelte';
import UsagePanel from '../src/components/UsagePanel.svelte';
import type { UsageSummary } from '../src/lib/types';

afterEach(cleanup);

test.each([
  { reported: 4, estimated: 0, label: '$4.00 reported' },
  { reported: 0, estimated: 4, label: '~$4.00 estimated' },
  { reported: 3, estimated: 1, label: '$4.00 accounted' },
])(
  'scope, monthly budget and provider/model totals label $label consistently',
  ({ reported, estimated, label }) => {
    const usage: UsageSummary = {
      promptTokens: 100,
      completionTokens: 20,
      reasoningTokens: 0,
      cachedInputTokens: 0,
      cacheWriteInputTokens: 0,
      costUsd: 4,
      reportedCostUsd: reported,
      estimatedCostUsd: estimated,
      unknownCostCount: 2,
      byModel: [
        {
          providerId: 'openrouter',
          modelId: 'model',
          promptTokens: 100,
          completionTokens: 20,
          cachedInputTokens: 0,
          cacheWriteInputTokens: 0,
          costUsd: 4,
          reportedCostUsd: reported,
          estimatedCostUsd: estimated,
          unknownCostCount: 2,
        },
      ],
    };
    const before = structuredClone(usage);
    const view = render(UsagePanel, {
      conversation: usage,
      day: usage,
      month: usage,
      budget: 10,
      onClose: vi.fn(),
    });
    const costCard = screen.getByRole('region', { name: 'Accounted cost for selected scope' });
    const budgetCard = screen.getByRole('region', { name: 'Monthly budget' });
    const modelRow = view.container.querySelector('.usage-model') as HTMLElement;
    expect(within(costCard).getByText(label)).toBeTruthy();
    expect(within(budgetCard).getByText(label)).toBeTruthy();
    expect(within(modelRow).getByText(label)).toBeTruthy();
    expect(screen.getByRole('progressbar').getAttribute('aria-valuetext')).toContain(label);
    expect(within(costCard).getByText(/2 responses with unknown cost/)).toBeTruthy();
    expect(within(budgetCard).getByText(/2 responses have unknown amounts/)).toBeTruthy();
    expect(
      within(budgetCard).getByText(
        /Known cost components are included; unknown amounts are excluded/,
      ),
    ).toBeTruthy();
    expect(within(modelRow).getByText(/2 unknown/)).toBeTruthy();
    expect(usage).toEqual(before);

    if (reported > 0 && estimated > 0) {
      expect(within(costCard).getByText('$3.00 reported · ~$1.00 estimated')).toBeTruthy();
      expect(within(modelRow).getByText(/\$3.00 reported · ~\$1.00 estimated/)).toBeTruthy();
      expect(view.container.textContent).not.toContain('~$4.00');
      expect(view.container.textContent).not.toContain('$4.00 reported');
    } else if (reported > 0) {
      expect(view.container.textContent).not.toContain('~');
      expect(view.container.textContent).not.toContain('$0.00 estimated');
    } else {
      expect(view.container.textContent).not.toContain('$0.00 reported');
    }
  },
);

test.each([0, 2])(
  'zero dollar totals with %s unknown responses stay quiet and exclude unknown amounts',
  (unknownCostCount) => {
    const usage: UsageSummary = {
      promptTokens: 0,
      completionTokens: 0,
      reasoningTokens: 0,
      cachedInputTokens: 0,
      cacheWriteInputTokens: 0,
      costUsd: 0,
      reportedCostUsd: 0,
      estimatedCostUsd: 0,
      unknownCostCount,
      byModel: [
        {
          providerId: 'openai',
          modelId: 'model',
          promptTokens: 0,
          completionTokens: 0,
          cachedInputTokens: 0,
          cacheWriteInputTokens: 0,
          costUsd: 0,
          reportedCostUsd: 0,
          estimatedCostUsd: 0,
          unknownCostCount,
        },
      ],
    };
    const view = render(UsagePanel, {
      conversation: usage,
      day: usage,
      month: usage,
      budget: 10,
      onClose: vi.fn(),
    });
    const modelRow = view.container.querySelector('.usage-model') as HTMLElement;
    expect(modelRow.querySelector('.model-cost strong')).toBeNull();
    expect(view.container.querySelector('.cost-bar')).toBeNull();
    expect(view.container.textContent).not.toMatch(/\$0\.00 (reported|estimated|accounted)/);
    expect(view.container.textContent).not.toContain('~$0.00');
    expect((screen.getByRole('progressbar') as HTMLProgressElement).value).toBe(0);
    if (unknownCostCount > 0) {
      expect(within(modelRow).getByText('2 unknown')).toBeTruthy();
      expect(screen.getByText(/Accounted total is incomplete/)).toBeTruthy();
    } else {
      expect(within(modelRow).getByText('No accounted charges')).toBeTruthy();
      expect(screen.queryByText(/Accounted total is incomplete/)).toBeNull();
    }
  },
);
