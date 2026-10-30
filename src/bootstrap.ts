import App from './App.svelte';
import 'katex/dist/katex.min.css';
import './style.css';
import { mount } from 'svelte';
import { applyAppearance, loadAppearance } from './lib/appearance';
import { markStartup } from './lib/startup-performance';

markStartup('modules-ready');
applyAppearance(loadAppearance());
mount(App, { target: document.getElementById('app')! });
