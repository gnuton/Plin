import '@testing-library/jest-dom/vitest';
import { afterEach, vi } from 'vitest';
import { cleanup } from '@testing-library/svelte';
import { resetSessionCache } from '../lib/session';

afterEach(() => {
  cleanup();
  document.head.querySelectorAll('meta[name="plin-session"]').forEach((node) => node.remove());
  resetSessionCache();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  localStorage.clear();
  sessionStorage.clear();
});
