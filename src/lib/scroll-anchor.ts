export interface ScrollAnchor {
  element: HTMLElement | null;
  offset: number;
  height: number;
  top: number;
}

/** Prefer a reading block within a tall message. Its identity survives maths,
 * code and image enhancement, unlike a whole-document height estimate. */
export function captureScrollAnchor(scroll: HTMLElement): ScrollAnchor {
  const top = scroll.getBoundingClientRect().top;
  const blocks = scroll.querySelectorAll<HTMLElement>(
    '.markdown > *, .sent-attachments .attachment-card, .message-foot',
  );
  const element = [...blocks].find((e) => e.getBoundingClientRect().bottom > top + 1) ?? null;
  return {
    element,
    offset: element ? element.getBoundingClientRect().top - top : 0,
    height: scroll.scrollHeight,
    top: scroll.scrollTop,
  };
}

/** First compensate for the actual prepend height, then retain the same reading
 * block through subsequent media reflow. Native anchoring is disabled on this
 * scroll surface so it cannot apply a competing adjustment. */
export function restoreScrollAnchor(scroll: HTMLElement, anchor: ScrollAnchor, prepend = false) {
  if (prepend) scroll.scrollTop = anchor.top + scroll.scrollHeight - anchor.height;
  if (anchor.element?.isConnected) {
    const delta =
      anchor.element.getBoundingClientRect().top -
      scroll.getBoundingClientRect().top -
      anchor.offset;
    if (Math.abs(delta) > 0.5) scroll.scrollTop += delta;
  }
}
