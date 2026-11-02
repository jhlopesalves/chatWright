/** Make a native visual viewport a keyboard stop only while it overflows.
 * Observe the content too: an intrinsic SVG/table can resize independently of
 * its viewport. No wheel handler is needed; vertical input chains to the chat. */
export function horizontalViewport(node: HTMLElement) {
  const update = () => {
    node.tabIndex = node.scrollWidth > node.clientWidth ? 0 : -1;
  };
  const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(update);
  observer?.observe(node);
  if (node.firstElementChild) observer?.observe(node.firstElementChild);
  window.addEventListener('resize', update);
  update();
  return {
    destroy() {
      observer?.disconnect();
      window.removeEventListener('resize', update);
    },
  };
}
