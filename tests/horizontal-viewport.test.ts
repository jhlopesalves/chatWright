import { afterEach, expect, test, vi } from 'vitest';
import { horizontalViewport } from '../src/lib/horizontal-viewport';

afterEach(() => vi.unstubAllGlobals());

test('horizontal viewport updates its keyboard stop when intrinsic content or pane width changes', () => {
  const node = document.createElement('div');
  node.append(document.createElement('svg'));
  let contentWidth = 884;
  Object.defineProperties(node, {
    scrollWidth: { get: () => contentWidth },
    clientWidth: { value: 1000 },
  });
  let resize: () => void = () => {};
  const observe = vi.fn(),
    disconnect = vi.fn();
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(callback: () => void) {
        resize = callback;
      }
      observe = observe;
      disconnect = disconnect;
    },
  );
  const action = horizontalViewport(node);
  expect(node.tabIndex).toBe(-1);
  expect(observe.mock.calls.map(([element]) => element)).toEqual([node, node.firstElementChild]);
  contentWidth = 1200;
  resize();
  expect(node.tabIndex).toBe(0);
  contentWidth = 884;
  window.dispatchEvent(new Event('resize'));
  expect(node.tabIndex).toBe(-1);
  action.destroy();
  expect(disconnect).toHaveBeenCalledOnce();
  contentWidth = 1200;
  window.dispatchEvent(new Event('resize'));
  expect(node.tabIndex).toBe(-1);
});
