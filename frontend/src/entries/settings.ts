import '../styles/tokens.css';
import '../styles/ui-primitives.css';
import '../styles/settings-shared.css';
import { mount } from 'svelte';
import SettingsApp from '../apps/settings/SettingsApp.svelte';

mount(SettingsApp, { target: document.getElementById('app')! });
