import { afterEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import Select from '../src/components/Select.svelte';

afterEach(cleanup);
const options = [
  { value: 'system', label: 'System' },
  { value: 'light', label: 'Light' },
  { value: 'dark', label: 'Dark' },
];
function show(disabled = false) {
  const onChange = vi.fn();
  const view = render(Select, { label: 'Theme', value: 'light', options, onChange, disabled });
  return { ...view, onChange, trigger: screen.getByRole('combobox', { name: 'Theme' }) };
}

test.each(['{Enter}', ' ', '{ArrowDown}', '{ArrowUp}'])(
  'Select opens by %s with selected and active options, and supports arrows without committing',
  async (key) => {
    const user = userEvent.setup();
    const { trigger, onChange } = show();
    trigger.focus();
    await user.keyboard(key);
    const list = screen.getByRole('listbox', { name: 'Theme' });
    expect(trigger.getAttribute('aria-controls')).toBe(list.id);
    expect(trigger.getAttribute('aria-expanded')).toBe('true');
    const light = screen.getByRole('option', { name: 'Light' });
    expect(light.getAttribute('aria-selected')).toBe('true');
    expect(trigger.getAttribute('aria-activedescendant')).toBe(light.id);
    await user.keyboard('{ArrowDown}');
    expect(trigger.getAttribute('aria-activedescendant')).toBe(
      screen.getByRole('option', { name: 'Dark' }).id,
    );
    await user.keyboard('{ArrowUp}');
    expect(trigger.getAttribute('aria-activedescendant')).toBe(light.id);
    expect(onChange).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(trigger);
  },
);

test.each(['{Enter}', ' '])('Home/End and %s select with focus restored', async (key) => {
  const user = userEvent.setup();
  const { trigger, onChange } = show();
  trigger.focus();
  await user.keyboard('{End}');
  expect(trigger.getAttribute('aria-activedescendant')).toBe(
    screen.getByRole('option', { name: 'Dark' }).id,
  );
  await user.keyboard('{Home}');
  expect(trigger.getAttribute('aria-activedescendant')).toBe(
    screen.getByRole('option', { name: 'System' }).id,
  );
  await user.keyboard(`{End}${key}`);
  expect(onChange).toHaveBeenCalledExactlyOnceWith('dark');
  expect(trigger.textContent).toBe('Dark');
  expect(screen.queryByRole('listbox')).toBeNull();
  expect(document.activeElement).toBe(trigger);
});

test('Escape cancels the highlight and stops propagation to the enclosing dialog', async () => {
  const user = userEvent.setup();
  const { trigger, onChange } = show();
  const escaped = vi.fn();
  window.addEventListener('keydown', escaped);
  await user.click(trigger);
  escaped.mockClear();
  await user.keyboard('{Escape}');
  expect(escaped).not.toHaveBeenCalled();
  window.removeEventListener('keydown', escaped);
  expect(screen.queryByRole('listbox')).toBeNull();
  expect(trigger.getAttribute('aria-expanded')).toBe('false');
  expect(trigger.hasAttribute('aria-activedescendant')).toBe(false);
  expect(document.activeElement).toBe(trigger);
  expect(onChange).not.toHaveBeenCalled();
});

test('pointer selection, outside dismissal and disabled state preserve the value contract', async () => {
  const user = userEvent.setup();
  const { trigger, onChange, rerender } = show();
  await user.click(trigger);
  await user.click(screen.getByRole('option', { name: 'System' }));
  expect(onChange).toHaveBeenCalledExactlyOnceWith('system');
  expect(document.activeElement).toBe(trigger);
  await user.click(trigger);
  await user.click(document.body);
  expect(screen.queryByRole('listbox')).toBeNull();
  expect(document.activeElement).toBe(trigger);
  await rerender({ disabled: true });
  expect(trigger).toHaveProperty('disabled', true);
  await user.click(trigger);
  await fireEvent.keyDown(trigger, { key: 'ArrowDown' });
  expect(screen.queryByRole('listbox')).toBeNull();
  expect(onChange).toHaveBeenCalledTimes(1);
});

test.each([false, true])('Tab commits and continues from the trigger (shift=%s)', async (shift) => {
  const user = userEvent.setup();
  const { trigger, onChange } = show();
  const next = document.createElement('button');
  next.textContent = 'Next';
  trigger.insertAdjacentElement(shift ? 'beforebegin' : 'afterend', next);
  await user.click(trigger);
  await user.keyboard('{End}');
  await user.tab({ shift });
  expect(onChange).toHaveBeenCalledWith('dark');
  expect(document.activeElement).toBe(next);
  expect(screen.queryByRole('listbox')).toBeNull();
});

test('typeahead highlights options; active options scroll into view', async () => {
  const user = userEvent.setup();
  const { trigger } = show();
  await user.click(trigger);
  const dark = screen.getByRole('option', { name: 'Dark' });
  dark.scrollIntoView = vi.fn();
  await user.keyboard('d');
  expect(trigger.getAttribute('aria-activedescendant')).toBe(dark.id);
  expect(dark.scrollIntoView).toHaveBeenCalledWith({ block: 'nearest' });
});
