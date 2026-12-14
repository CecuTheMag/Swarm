import '@fontsource-variable/geologica';
import '@fontsource-variable/jetbrains-mono';
import '$web/app.css';
import './app.css';
import { mount } from 'svelte';
import App from './App.svelte';

mount(App, { target: document.getElementById('app')! });
