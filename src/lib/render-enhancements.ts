import { enhanceMarkdownElement } from './markdown';

interface Job {
  root: HTMLElement;
  elements: HTMLElement[];
  index: number;
  cancelled: boolean;
}
const jobs: Job[] = [];
let scheduled = false;

/** A single queue bounds enhancement work across messages. Idle deadlines have
 * a timeout so a busy browser still progresses; MessageChannel is the WebKit
 * fallback. A frame precedes the first batch to let useful Markdown paint. */
function schedule() {
  if (scheduled || !jobs.length) return;
  scheduled = true;
  const enqueue = () => {
    if (typeof window.requestIdleCallback === 'function')
      window.requestIdleCallback(drain, { timeout: 250 });
    else if (typeof MessageChannel !== 'undefined') {
      const channel = new MessageChannel();
      channel.port1.onmessage = () => {
        channel.port1.close();
        channel.port2.close();
        drain();
      };
      channel.port2.postMessage(null);
    } else setTimeout(drain, 0); // Non-browser test environments only.
  };
  if (typeof requestAnimationFrame === 'function' && document.visibilityState !== 'hidden') {
    let queued = false;
    const start = () => {
      if (queued) return;
      queued = true;
      document.removeEventListener('visibilitychange', hidden);
      enqueue();
    };
    const hidden = () => {
      if (document.visibilityState === 'hidden') start();
    };
    document.addEventListener('visibilitychange', hidden);
    requestAnimationFrame(start);
  } else enqueue();
}
function drain() {
  scheduled = false;
  const began = performance.now();
  while (jobs.length) {
    const job = jobs[0];
    if (job.cancelled || !job.root.isConnected) {
      jobs.shift();
      continue;
    }
    const element = job.elements[job.index++];
    if (element?.isConnected) enhanceMarkdownElement(element);
    if (job.index >= job.elements.length) {
      job.root.dataset.renderStage = 'enhanced';
      job.root.dispatchEvent(new CustomEvent('markdown-enhanced', { bubbles: true }));
      jobs.shift();
    }
    // At least one element per batch, including under continuous activity.
    if (performance.now() - began >= 6) break;
  }
  schedule();
}

export function enqueueEnhancements(root: HTMLElement): () => void {
  const job: Job = {
    root,
    elements: [
      ...root.querySelectorAll<HTMLElement>(
        'code[data-code-language],.math-source[data-math-source]',
      ),
    ],
    index: 0,
    cancelled: false,
  };
  jobs.push(job);
  schedule();
  return () => {
    job.cancelled = true;
  };
}

/** Offscreen history is enhanced when it approaches the viewport. Cancellation
 * prevents an old stream/final job touching a newer render or unmounted page. */
export function enhanceRendered(root: HTMLElement, input: { html: string; streaming: boolean }) {
  let cancel: (() => void) | undefined;
  let observer: IntersectionObserver | undefined;
  function update(value: typeof input) {
    cancel?.();
    observer?.disconnect();
    root.dataset.renderStage = value.streaming ? 'streaming' : 'basic';
    if (value.streaming) return;
    const run = () => {
      observer?.disconnect();
      cancel = enqueueEnhancements(root);
    };
    if (typeof IntersectionObserver === 'undefined') run();
    else {
      observer = new IntersectionObserver(
        (entries) => {
          if (entries.some((e) => e.isIntersecting)) run();
        },
        { rootMargin: '300px' },
      );
      observer.observe(root);
    }
  }
  update(input);
  return {
    update,
    destroy() {
      cancel?.();
      observer?.disconnect();
    },
  };
}
