<script lang="ts">
  export let name:
    | 'star'
    | 'search'
    | 'plus'
    | 'folder'
    | 'more'
    | 'menu'
    | 'close'
    | 'back'
    | 'forward'
    | 'play'
    | 'pause'
    | 'paperclip'
    | 'globe'
    | 'settings'
    | 'usage'
    | 'pin'
    | 'archive'
    | 'trash'
    | 'branch'
    | 'down'
    | 'up'
    | 'copy'
    | 'edit'
    | 'info'
    | 'retry'
    | 'sidebar'
    | 'send'
    | 'stop'
    | 'book'
    | 'chart'
    | 'check';
  export let size = 18;
  const paths: Record<typeof name, string[]> = {
    star: ['M12 3l2.8 5.7 6.2.9-4.5 4.4 1.1 6.2-5.6-3-5.6 3 1.1-6.2L3 9.6l6.2-.9Z'],
    search: ['M21 21l-4.5-4.5', 'M19 10.5a8.5 8.5 0 1 1-17 0 8.5 8.5 0 0 1 17 0'],
    plus: ['M12 5v14M5 12h14'],
    folder: ['M3 7V5h6l2 2h10v13H3Z'],
    more: ['M4 12h.01M12 12h.01M20 12h.01'],
    menu: ['M4 6h16M4 12h16M4 18h16'],
    close: ['M6 6l12 12M6 18L18 6'],
    back: ['M15 5l-7 7 7 7'],
    forward: ['M9 5l7 7-7 7'],
    play: ['M8 5l11 7-11 7Z'],
    pause: ['M8 5v14M16 5v14'],
    paperclip: [
      'M21 11l-9 9a6 6 0 0 1-8.5-8.5l10-10a4 4 0 0 1 5.7 5.7l-10 10a2 2 0 0 1-2.8-2.8L16 5',
    ],
    globe: [
      'M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0',
      'M3 12h18M12 3a18 18 0 0 1 0 18 18 18 0 0 1 0-18',
    ],
    settings: [
      'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8',
      'M9 3h6l1 3 3 1 2 5-2 5-3 1-1 3H9l-1-3-3-1-2-5 2-5 3-1Z',
    ],
    usage: ['M4 3v17h17M8 16v-5M13 16V7M18 16V4'],
    pin: ['M9 3h6l-1 6 4 4v2H6v-2l4-4ZM12 15v7'],
    archive: ['M3 3h18v4H3ZM5 7v14h14V7M9 11h6'],
    trash: ['M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7M14 10v7'],
    branch: ['M6 3v12a4 4 0 0 0 4 4h8M6 7h8a4 4 0 0 0 4-4M16 17l2 2-2 2'],
    down: ['M5 9l7 7 7-7'],
    up: ['M5 15l7-7 7 7'],
    copy: ['M8 8h13v13H8ZM16 8V3H3v13h5'],
    edit: ['M15 4l5 5M4 20l5-1L21 7l-5-5L4 14Z'],
    info: ['M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0', 'M12 11v6M12 7h.01'],
    retry: ['M3 10a9 9 0 1 1 2 8', 'M3 4v6h6'],
    sidebar: ['M3 4h18v16H3ZM9 4v16'],
    send: ['M12 20V4M5 11l7-7 7 7'],
    stop: ['M5 5h14v14H5Z'],
    book: ['M12 5v15', 'M3 4h4a7 7 0 0 1 5 2 7 7 0 0 1 5-2h4v15h-4a7 7 0 0 0-5 2 7 7 0 0 0-5-2H3Z'],
    chart: ['M4 4v16h16', 'M8 15l4-5 4 3 4-7'],
    check: ['M5 12l4 4L19 6'],
  };
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.7"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  focusable="false"
>
  {#each paths[name] as d}<path {d} />{/each}
</svg>
