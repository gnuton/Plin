import { describe, expect, it, vi } from 'vitest';
import { getSessionToken, hasSessionToken, resetSessionCache, SESSION_PLACEHOLDER } from './session';
import { TEST_TOKEN, PLACEHOLDER_TOKEN, setSessionMeta } from '../test/fixtures';

function addMeta(content: string) {
  const meta = document.createElement('meta');
  meta.setAttribute('name', 'plin-session');
  meta.setAttribute('content', content);
  document.head.appendChild(meta);
}

describe('session token bootstrap', () => {
  it('reads the token from the served meta tag into module memory once', () => {
    addMeta(TEST_TOKEN);
    expect(hasSessionToken()).toBe(true);
    expect(getSessionToken()).toBe(TEST_TOKEN);
    // Subsequent reads are served from module memory even if the meta changes.
    document.querySelector('meta[name="plin-session"]')?.setAttribute('content', 'changed');
    expect(getSessionToken()).toBe(TEST_TOKEN);
  });

  it('returns null for missing meta, placeholder, whitespace, or control characters', () => {
    expect(getSessionToken()).toBeNull();
    resetSessionCache();
    addMeta(PLACEHOLDER_TOKEN);
    expect(getSessionToken()).toBeNull();
    expect(SESSION_PLACEHOLDER).toBe('__PLIN_TOKEN__');
    resetSessionCache();
    document.head.querySelectorAll('meta[name="plin-session"]').forEach((node) => node.remove());
    addMeta('bad token with spaces');
    expect(getSessionToken()).toBeNull();
    resetSessionCache();
    document.head.querySelectorAll('meta[name="plin-session"]').forEach((node) => node.remove());
    addMeta('bad\u0000token');
    expect(getSessionToken()).toBeNull();
  });

  it('never writes the token to browser storage or console', () => {
    const log = vi.spyOn(console, 'log').mockImplementation(() => {});
    const info = vi.spyOn(console, 'info').mockImplementation(() => {});
    const debug = vi.spyOn(console, 'debug').mockImplementation(() => {});
    setSessionMeta(TEST_TOKEN);
    expect(getSessionToken()).toBe(TEST_TOKEN);
    expect(localStorage.length).toBe(0);
    expect(sessionStorage.length).toBe(0);
    expect(log).not.toHaveBeenCalled();
    expect(info).not.toHaveBeenCalled();
    expect(debug).not.toHaveBeenCalled();
  });
});
