import { markStartup } from './lib/startup-performance';

markStartup('entry');
// This one bootstrap boundary measures application-module loading separately
// from shell mounting. Rich-render imports remain static within the app graph.
void import('./bootstrap').catch((error) => {
  console.error('Application startup failed', error);
  const root = document.getElementById('app');
  if (root) root.textContent = 'Could not open Personal Chat. Restart the application.';
});
