import { afterEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import CapabilityLauncher from '../src/components/CapabilityLauncher.svelte';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

test('the file/mode menu remains usable when keyboard dismissal resizes the WebView', async () => {
  const files = vi.fn();
  render(CapabilityLauncher, {
    onFiles: files,
    onModesChange: vi.fn(),
    onWebChange: vi.fn(),
  });
  const trigger = screen.getByRole('button', { name: 'Add files or choose a mode' });
  const bounds = vi.spyOn(trigger, 'getBoundingClientRect');
  bounds.mockReturnValue(new DOMRect(16, 300, 44, 44));
  await userEvent.click(trigger);
  const menu = screen.getByRole('menu', { name: 'Composer capabilities' });
  const selected = document.activeElement;
  expect(menu.style.top).toBe('294px');

  bounds.mockReturnValue(new DOMRect(16, 500, 44, 44));
  await fireEvent(window, new Event('resize'));
  expect(screen.getByRole('menu')).toBe(menu);
  expect(document.activeElement).toBe(selected);
  expect(menu.style.top).toBe('494px');
  await userEvent.click(screen.getByRole('menuitem', { name: /^Add files/ }));
  expect(files).toHaveBeenCalledOnce();
  expect(screen.queryByRole('menu')).toBeNull();
});
