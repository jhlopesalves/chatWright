<script lang="ts">
  import { onMount, onDestroy, tick } from 'svelte';
  import Icon from './Icon.svelte';
  import { api } from '../lib/api';
  import {
    artifactConsoleEntry,
    buildArtifactDocument,
    MAX_CONSOLE_ENTRIES,
    type ArtifactCandidate,
    type ArtifactConsoleEntry,
    type ArtifactSource,
  } from '../lib/artifacts';
  export let artifact: ArtifactCandidate;
  export let onClose: () => void;
  export let overlay = false;
  export let returnFocus: HTMLElement | null = null;
  const tabs = ['Preview', 'Code', 'Console'] as const;
  let tab: (typeof tabs)[number] = 'Preview';
  let language: keyof ArtifactSource = 'html';
  let source = { ...artifact.source };
  let entries: ArtifactConsoleEntry[] = [];
  let url = '';
  let runId = '';
  let error = '';
  let iframe: HTMLIFrameElement;
  let panel: HTMLElement;
  let previousFocus: HTMLElement | null = null;
  let loadedArtifact = artifact;
  let executionAvailable = false;
  let checkingExecution = true;
  let alive = true;
  $: if (artifact !== loadedArtifact) {
    release();
    source = { ...artifact.source };
    language = 'html';
    loadedArtifact = artifact;
  }
  function release() {
    if (url) URL.revokeObjectURL(url);
    url = '';
    runId = '';
    entries = [];
    error = '';
  }
  function run() {
    if (!executionAvailable) return;
    release();
    entries = [];
    error = '';
    runId = crypto.randomUUID();
    try {
      const nonce =
        document.querySelector<HTMLMetaElement>('meta[name="artifact-script-nonce"]')?.content ??
        '';
      url = URL.createObjectURL(
        new Blob([buildArtifactDocument(source, runId, nonce)], { type: 'text/html' }),
      );
    } catch (failure) {
      error = `Could not build Artifact: ${failure instanceof Error ? failure.message : String(failure)}`;
    }
  }
  function receive(event: MessageEvent) {
    const entry = artifactConsoleEntry(event, iframe?.contentWindow ?? null, runId);
    if (entry) entries = [...entries.slice(-(MAX_CONSOLE_ENTRIES - 1)), entry];
  }
  async function selectTab(next: (typeof tabs)[number]) {
    tab = next;
    await tick();
    panel.querySelector<HTMLButtonElement>('[role="tab"][aria-selected="true"]')?.focus();
  }
  function tabKey(event: KeyboardEvent) {
    const index = tabs.indexOf(tab);
    const next =
      event.key === 'ArrowRight'
        ? (index + 1) % tabs.length
        : event.key === 'ArrowLeft'
          ? (index + tabs.length - 1) % tabs.length
          : event.key === 'Home'
            ? 0
            : event.key === 'End'
              ? tabs.length - 1
              : -1;
    if (next >= 0) {
      event.preventDefault();
      void selectTab(tabs[next]);
    }
  }
  function panelKey(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
    }
    if (!overlay || event.key !== 'Tab') return;
    const controls = Array.from(
      panel.querySelectorAll<HTMLElement>(
        'button:not(:disabled), textarea, iframe, [tabindex="0"]',
      ),
    ).filter((element) => !element.closest('[hidden]') && element.tabIndex >= 0);
    const first = controls[0],
      last = controls.at(-1);
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last?.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first?.focus();
    }
  }
  onMount(() => {
    void api
      .artifactExecutionAvailable()
      .then((available) => {
        if (alive) executionAvailable = available;
      })
      .catch(() => {
        // An unavailable native policy check must never enable generated code.
        if (alive) error = 'Could not verify Artifact isolation on this device.';
      })
      .finally(() => {
        if (alive) checkingExecution = false;
      });
    previousFocus = returnFocus ?? (document.activeElement as HTMLElement | null);
    panel.querySelector<HTMLButtonElement>('[aria-label="Close Artifact"]')?.focus();
  });
  onDestroy(() => {
    alive = false;
    release();
    // Switching Artifacts or conversations may already have moved focus to
    // another message/navigation control. Do not steal that new focus.
    if (!panel.contains(document.activeElement) && document.activeElement !== document.body) return;
    // Wait until the responsive overlay has removed background inertness.
    void tick().then(() => {
      if (document.activeElement !== document.body && !panel.contains(document.activeElement))
        return;
      if (previousFocus?.isConnected) previousFocus.focus({ preventScroll: true });
      else document.querySelector<HTMLTextAreaElement>('textarea[aria-label="Message"]')?.focus();
    });
  });
</script>

<svelte:window onmessage={receive} />
<svelte:element
  this={overlay ? 'section' : 'aside'}
  class="artifact-panel"
  role={overlay ? 'dialog' : 'complementary'}
  aria-modal={overlay ? true : undefined}
  aria-label="Artifact"
  bind:this={panel}
  onkeydown={panelKey}
>
  <header class="artifact-heading">
    <h2>Artifact</h2>
    <button
      class="icon-button"
      type="button"
      aria-label="Close Artifact"
      title="Close Artifact"
      onclick={onClose}><Icon name="close" /></button
    >
  </header>
  <div class="artifact-toolbar">
    <div class="artifact-tabs" role="tablist" aria-label="Artifact views">
      {#each tabs as item}
        <button
          type="button"
          role="tab"
          id={`artifact-tab-${item}`}
          aria-controls={`artifact-view-${item}`}
          aria-selected={tab === item}
          tabindex={tab === item ? 0 : -1}
          onkeydown={tabKey}
          onclick={() => selectTab(item)}>{item}</button
        >
      {/each}
    </div>
    <div class="artifact-run-actions">
      <button
        class="secondary"
        type="button"
        onclick={() => {
          release();
          source = { ...artifact.source };
        }}>Reset</button
      >
      <button class="primary" type="button" disabled={!executionAvailable} onclick={run}>Run</button
      >
    </div>
  </div>
  <p class="hint artifact-sandbox-note">
    {#if checkingExecution}Checking preview availability…
    {:else if !executionAvailable}Artifact execution is unavailable on this device because its
      native bridge cannot be isolated from generated code. You can review and edit the source in
      Code.
    {:else}Sandboxed preview · external network access is disabled.{/if}
  </p>
  {#if error}<p class="error small artifact-error" role="alert">{error}</p>{/if}
  <div
    class="artifact-view artifact-preview"
    role="tabpanel"
    id="artifact-view-Preview"
    aria-labelledby="artifact-tab-Preview"
    hidden={tab !== 'Preview'}
  >
    {#if url}{#key url}
        <iframe
          bind:this={iframe}
          src={url}
          sandbox="allow-scripts"
          title="Artifact preview"
          referrerpolicy="no-referrer"
          allow="camera 'none'; microphone 'none'; geolocation 'none'; clipboard-read 'none'; clipboard-write 'none'"
        ></iframe>
      {/key}{:else}
      <div class="artifact-empty">
        <h3>
          {!checkingExecution && !executionAvailable
            ? 'Preview unavailable'
            : 'Preview has not been run'}
        </h3>
        <p class="hint">
          {executionAvailable
            ? 'Review the source in Code, then choose Run to preview it.'
            : 'The source remains available in Code.'}
        </p>
      </div>
    {/if}
  </div>
  <div
    class="artifact-view artifact-code"
    role="tabpanel"
    id="artifact-view-Code"
    aria-labelledby="artifact-tab-Code"
    hidden={tab !== 'Code'}
  >
    <div class="scope-switch" role="group" aria-label="Artifact source language">
      {#each [['html', 'HTML'], ['css', 'CSS'], ['javascript', 'JavaScript']] as [key, label]}
        {#if key === 'html' || artifact.source[key as keyof ArtifactSource]}
          <button
            type="button"
            aria-pressed={language === key}
            onclick={() => (language = key as keyof ArtifactSource)}>{label}</button
          >
        {/if}
      {/each}
    </div>
    <textarea
      aria-label={`Artifact ${language === 'html' ? 'HTML' : language === 'css' ? 'CSS' : 'JavaScript'} source`}
      bind:value={source[language]}
      spellcheck="false"
      autocapitalize="off"
      autocomplete="off"
      wrap="off"></textarea>
  </div>
  <div
    class="artifact-view artifact-console"
    role="tabpanel"
    id="artifact-view-Console"
    aria-labelledby="artifact-tab-Console"
    hidden={tab !== 'Console'}
    tabindex="0"
  >
    <div class="artifact-console-heading">
      <span class="hint">{entries.length} entries</span><button
        class="subtle"
        type="button"
        onclick={() => (entries = [])}>Clear</button
      >
    </div>
    {#if entries.length}<ol aria-label="Artifact console entries">
        {#each entries as entry}<li class={`console-${entry.level}`}>
            <time datetime={new Date(entry.timestamp).toISOString()}
              >{new Date(entry.timestamp).toLocaleTimeString()}</time
            ><span>{entry.level}</span>
            <pre>{entry.values.join(' ')}</pre>
          </li>{/each}
      </ol>{:else}<p class="hint">No console output.</p>{/if}
  </div>
</svelte:element>
