// Session token bootstrap.
//
// The built `index.html` contains the placeholder meta tag
// `<meta name="plin-session" content="__PLIN_TOKEN__">`. When plind serves the
// SPA it replaces that tag with the per-session bearer token. The token is
// read once from the meta tag into module memory and never written to
// localStorage/sessionStorage, logs, console, or application DOM.

export const SESSION_META_NAME = 'plin-session';
export const SESSION_PLACEHOLDER = '__PLIN_TOKEN__';

let cachedToken: string | null | undefined;

function readMetaToken(doc: Document): string | null {
  const meta = doc.querySelector(`meta[name="${SESSION_META_NAME}"]`);
  const raw = meta?.getAttribute('content')?.trim() ?? '';
  if (!raw || raw === SESSION_PLACEHOLDER) {
    return null;
  }
  if (raw.length > 512 || /[\u0000-\u001F\u007F\s]/.test(raw)) {
    return null;
  }
  return raw;
}

/**
 * Returns the session token captured from the daemon-injected meta tag, or
 * null when the page was not served by plind (for example Vite dev mode).
 */
export function getSessionToken(): string | null {
  if (cachedToken === undefined) {
    cachedToken = typeof document === 'undefined' ? null : readMetaToken(document);
  }
  return cachedToken;
}

export function hasSessionToken(): boolean {
  return getSessionToken() !== null;
}

/** Test-only helper to re-read the meta tag after replacing it between tests. */
export function resetSessionCache(): void {
  cachedToken = undefined;
}
