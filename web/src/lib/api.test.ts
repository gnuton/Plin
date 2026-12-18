import { describe, expect, it, vi } from 'vitest';
import {
  ApiError,
  disableFeed,
  enableFeed,
  friendlyHttpError,
  getStatus,
  validateFeed,
} from './api';
import { installFetchMock, jsonResponse, makeFeedEnabled, setSessionMeta, TEST_TOKEN } from '../test/fixtures';
import { resetSessionCache } from './session';

describe('API error mapping', () => {
  it('maps 401, 403, 409, 400, and 5xx to actionable messages', () => {
    const unauthorized = friendlyHttpError(401, 'unauthorized', 'bad token');
    expect(unauthorized.status).toBe(401);
    expect(unauthorized.message).toContain('Session unauthorized (401)');
    expect(unauthorized.message).toContain('Restart plind');

    const csrf = friendlyHttpError(403, 'csrf_required', 'missing header');
    expect(csrf.message).toContain('Request blocked (403)');
    expect(csrf.message).toContain('Reload the UI from plind');
    const forbidden = friendlyHttpError(403, 'forbidden_origin', 'bad origin');
    expect(forbidden.message).toContain('Request forbidden (403)');
    expect(forbidden.message).toContain('loopback address');

    expect(friendlyHttpError(409, 'feed_disabled', 'feed is disabled').message).toContain(
      'Open Tables is disabled. Enable it explicitly before installing entries.',
    );
    expect(friendlyHttpError(409, 'automation_disabled', 'automation is disabled').message).toContain(
      'Automatic installation is disabled',
    );
    expect(friendlyHttpError(409, 'destination_exists', 'entry exists').message).toContain(
      'Conflict (409). entry exists',
    );
    expect(friendlyHttpError(400, 'policy_not_accepted', 'policy').message).toContain(
      'accept the Open Tables policy',
    );
    expect(friendlyHttpError(500, 'diagnostics_failed', 'boom').message).toContain(
      'plind reported an internal error (500). boom',
    );
    expect(friendlyHttpError(418, 'teapot', '').message).toContain('Request failed (418)');
  });

  it('refuses to call fetch when the page was not served by plind', async () => {
    resetSessionCache();
    const fetchMock = vi.fn();
    vi.stubGlobal('fetch', fetchMock);
    await expect(getStatus()).rejects.toMatchObject({
      code: 'no_session',
      message: expect.stringContaining('Not served by plind'),
    });
    expect(fetchMock).not.toHaveBeenCalled();
  });
});

describe('API client requests', () => {
  it('sends bearer auth on GET and bearer + JSON + CSRF on mutations', async () => {
    setSessionMeta(TEST_TOKEN);
    const { calls } = installFetchMock((url, init) => {
      const method = init.method ?? 'GET';
      if (url === '/api/v1/feed/enable' && method === 'POST') {
        return jsonResponse(makeFeedEnabled());
      }
      if (url === '/api/v1/feed/disable' && method === 'POST') {
        return jsonResponse(makeFeedEnabled({ enabled: false }));
      }
      if (url === '/api/v1/feed/validate' && method === 'POST') {
        return jsonResponse({ valid: false });
      }
      return jsonResponse({ status: 'ok' });
    });

    await getStatus();
    await enableFeed(true, false);
    await disableFeed();
    await validateFeed('/tmp/feed.json');

    expect(calls[0].method).toBe('GET');
    expect(calls[0].headers.authorization).toBe(`Bearer ${TEST_TOKEN}`);
    expect(calls[0].headers['content-type']).toBeUndefined();
    expect(calls[0].headers['x-plin-csrf']).toBeUndefined();

    for (const call of calls.slice(1)) {
      expect(call.method).toBe('POST');
      expect(call.headers.authorization).toBe(`Bearer ${TEST_TOKEN}`);
      expect(call.headers['content-type']).toBe('application/json');
      expect(call.headers['x-plin-csrf']).toBe('1');
    }
    expect(calls[1].body).toEqual({ accept_policy: true, automation: false });
    expect(calls[2].body).toEqual({});
    expect(calls[3].body).toEqual({ manifest_path: '/tmp/feed.json' });
  });

  it('reports network failures as a friendly ApiError', async () => {
    setSessionMeta(TEST_TOKEN);
    vi.stubGlobal('fetch', vi.fn(async () => Promise.reject(new TypeError('Failed to fetch'))));
    const error = await getStatus().catch((caught: unknown) => caught);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).code).toBe('network_error');
    expect((error as ApiError).message).toContain('Cannot reach plind');
  });

  it('reports malformed or empty success responses', async () => {
    setSessionMeta(TEST_TOKEN);
    vi.stubGlobal('fetch', vi.fn(async () => new Response('', { status: 200 })));
    await expect(getStatus()).rejects.toMatchObject({
      code: 'invalid_response',
      message: expect.stringContaining('Unexpected response from plind (HTTP 200)'),
    });
  });
});
