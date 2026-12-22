// Embedded by Rust only when experimental-sync is enabled; never in Vite output.
(() => {
  if (document.getElementById('synthetic-sync-lab')) return;
  const panel = document.createElement('details');
  panel.id = 'synthetic-sync-lab';
  panel.open = true;
  panel.style.cssText =
    'position:fixed;bottom:0;left:0;right:0;z-index:9999;padding:8px;background:#fff;color:#111;border:2px solid #333;font:13px sans-serif;max-height:45vh;overflow:auto';
  const summary = document.createElement('summary');
  summary.textContent = 'Synchronisation lab — synthetic data only';
  panel.append(summary);
  const status = document.createElement('pre');
  status.id = 'synthetic-sync-result';
  status.style.cssText = 'white-space:pre-wrap;max-height:20vh;overflow:auto';
  status.textContent =
    sessionStorage.getItem('synthetic-sync-result') || 'No synchronisation requested.';
  for (const [action, label] of [
    ['seed', 'Seed synthetic chat'],
    ['append-ubuntu', 'Append Ubuntu'],
    ['append-android', 'Append Android'],
    ['sync', 'Synchronise emulator'],
    ['sync-offline', 'Test disconnected'],
    ['inspect', 'Inspect local store'],
  ]) {
    const button = document.createElement('button');
    button.textContent = label;
    button.dataset.syncAction = action;
    button.style.cssText =
      'margin:3px;padding:8px;border:1px solid #333;color:#111;background:#eee';
    button.onclick = async () => {
      const buttons = panel.querySelectorAll('button');
      buttons.forEach((item) => (item.disabled = true));
      try {
        const result = await window.__TAURI_INTERNALS__.invoke('sync_experiment', { action });
        status.textContent = JSON.stringify(result, null, 2);
        sessionStorage.setItem('synthetic-sync-result', status.textContent);
      } catch (error) {
        status.textContent = String(error);
        sessionStorage.setItem('synthetic-sync-result', status.textContent);
      } finally {
        buttons.forEach((item) => (item.disabled = false));
      }
    };
    panel.append(button);
  }
  const refresh = document.createElement('button');
  refresh.textContent = 'Reload chats';
  refresh.onclick = () => location.reload();
  const hide = document.createElement('button');
  hide.textContent = 'Hide lab controls';
  hide.onclick = () => (panel.open = false);
  panel.append(refresh, hide, status);
  document.body.append(panel);
})();
