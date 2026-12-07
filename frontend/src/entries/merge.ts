import '../styles/tokens.css';
import '../styles/ui-primitives.css';
import '../styles/workbench.css';
import { mount } from 'svelte';
import MergeApp from '../apps/merge/MergeApp.svelte';

mount(MergeApp, { target: document.getElementById('app')! });
