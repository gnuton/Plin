import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import App from './App.svelte';
import {
  TEST_TOKEN,
  PLACEHOLDER_TOKEN,
  defaultApiHandler,
  defaultEntry,
  errorResponse,
  installFetchMock,
  jsonResponse,
  makeDiagnostics,
  makeExport,
  makeFeedDisabled,
  makeFeedEnabled,
  makeInstall,
  makeProfiles,
  makeStatus,
  makeValidate,
  setSessionMeta,
  type FetchCall,
} from './test/fixtures';

function waitForTokenSafe(): void {
  const token = TEST_TOKEN;
  expect(document.body.textContent ?? '').not.toContain(token);
  expect(document.body.innerHTML).not.toContain(token);
  expect(localStorage.length).toBe(0);
  expect(sessionStorage.length).toBe(0);
}

function findCall(calls: FetchCall[], url: string, method = 'GET'): FetchCall {
  const found = calls.find((call) => call.url === url && call.method === method);
  expect(found, `expected ${method} ${url} in ${JSON.stringify(calls.map((call) => `${call.method} ${call.url}`))}`).toBeTruthy();
  return found!;
}

function callCount(calls: FetchCall[], url: string, method = 'GET'): number {
  return calls.filter((call) => call.url === url && call.method === method).length;
}

describe('Plin app bootstrap and dashboard', () => {
  it('loads status, profiles, feed, and diagnostics with bearer auth and renders live data', async () => {
    const consoleSpies = [
      vi.spyOn(console, 'log').mockImplementation(() => {}),
      vi.spyOn(console, 'info').mockImplementation(() => {}),
      vi.spyOn(console, 'warn').mockImplementation(() => {}),
      vi.spyOn(console, 'error').mockImplementation(() => {}),
      vi.spyOn(console, 'debug').mockImplementation(() => {}),
    ];
    setSessionMeta(TEST_TOKEN);
    const { calls } = installFetchMock(defaultApiHandler({}));
    const { container } = render(App);

    expect(await screen.findByRole('heading', { name: 'Dashboard' })).toBeInTheDocument();
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    expect(screen.getByText('1h 2m 5s')).toBeInTheDocument();
    expect(screen.getByTestId('daemon-status-pill')).toHaveTextContent('Daemon online');
    expect(screen.getByText('$HOME/.config/plin/config.toml')).toBeInTheDocument();
    expect(screen.getAllByText('cabinet').length).toBeGreaterThan(0);
    expect(screen.getByText('vpx-10.9.0-7328-plin.1', { selector: '.badge' })).toBeInTheDocument();
    expect(screen.getByTestId('last-launch')).toHaveTextContent('vps:1');
    expect(screen.getByTestId('last-launch')).toHaveTextContent('RETURN');
    expect(screen.getByTestId('active-launch-none')).toHaveTextContent('No active launch');
    expect(screen.getByTestId('gamepad-status')).toHaveTextContent(/keyboard/i);

    await waitFor(() => {
      expect(callCount(calls, '/api/v1/status')).toBe(1);
      expect(callCount(calls, '/api/v1/profiles')).toBe(1);
      expect(callCount(calls, '/api/v1/feed')).toBe(1);
      expect(callCount(calls, '/api/v1/diagnostics')).toBe(1);
    });
    expect(calls.every((call) => call.method === 'GET')).toBe(true);
    for (const call of calls) {
      expect(call.url.startsWith('/api/')).toBe(true);
      expect(call.headers.authorization).toBe(`Bearer ${TEST_TOKEN}`);
      expect(call.headers['x-plin-csrf']).toBeUndefined();
      expect(call.headers['content-type']).toBeUndefined();
      expect(call.body).toBeUndefined();
    }
    expect(calls.some((call) => call.url.includes('/feed/install') || call.url.includes('/feed/validate'))).toBe(false);

    // Navigate through every panel and verify real API-backed content.
    await fireEvent.click(screen.getByRole('button', { name: 'Displays' }));
    expect(await screen.findByRole('heading', { name: 'Displays & profiles' })).toBeInTheDocument();
    expect(screen.getByText('DP-1')).toBeInTheDocument();
    expect(screen.getByText('HDMI-A-1')).toBeInTheDocument();
    expect(screen.getByText('DP-2')).toBeInTheDocument();
    expect(screen.getByText('1080×1920 @ 120 Hz · 32-bit')).toBeInTheDocument();
    expect(screen.getByText('OS normal · render 90°')).toBeInTheDocument();
    expect(screen.getAllByText(/pinscape-pico-opd · 90 kg/).length).toBeGreaterThan(0);
    expect(screen.getAllByText('standard-gamepad').length).toBeGreaterThan(0);
    expect(screen.getByText('No displays assigned in this profile.')).toBeInTheDocument();
    expect(screen.getByText('DP-1')).toBeInTheDocument();
    const fullFingerprint = 'edid:sha256:eba8cb543fd889225926a1c4bc72c674e259e49f135bce1c106baf3a5586208a';
    expect(container.textContent).not.toContain(fullFingerprint);
    expect(screen.getAllByText(/edid:sha256:.*…/).length).toBeGreaterThan(0);
    const roleNames = ['playfield', 'backglass', 'dmd', 'topper'];
    for (const roleName of roleNames) {
      expect(screen.getAllByText(roleName, { selector: '.role-chip-name' }).length).toBeGreaterThan(0);
    }

    await fireEvent.click(screen.getByRole('button', { name: 'Open Tables' }));
    expect(await screen.findByRole('heading', { name: 'Open Tables feed' })).toBeInTheDocument();
    expect(screen.getByText('disabled by default')).toBeInTheDocument();
    expect(screen.getByText(/No table is downloaded or installed on application start/i)).toBeInTheDocument();
    expect(screen.getByTestId('installed-empty')).toHaveTextContent('No Open Tables entries are installed');

    await fireEvent.click(screen.getByRole('button', { name: 'Diagnostics' }));
    expect(await screen.findByRole('heading', { name: 'Diagnostics' })).toBeInTheDocument();
    expect(screen.getByText('plind.log')).toBeInTheDocument();
    expect(screen.getByText('2.0 KiB')).toBeInTheDocument();
    expect(screen.getByText(/Nothing is uploaded and no network request is made/)).toBeInTheDocument();

    waitForTokenSafe();
    for (const spy of consoleSpies) {
      for (const call of spy.mock.calls) {
        expect(call.map(String).join(' ')).not.toContain(TEST_TOKEN);
      }
    }
  });

  it('shows a clear not-served-by-plind state in dev/placeholder mode without calling fetch', () => {
    setSessionMeta(PLACEHOLDER_TOKEN);
    const { mock } = installFetchMock(defaultApiHandler({}));
    const { container } = render(App);
    expect(screen.getByRole('heading', { name: 'Not served by plind' })).toBeInTheDocument();
    expect(screen.getByText(/plind --web-dir web\/dist/)).toBeInTheDocument();
    expect(screen.getByText(/does not provide a token and does not fabricate one/i)).toBeInTheDocument();
    expect(mock).not.toHaveBeenCalled();
    expect(container.textContent).not.toContain(PLACEHOLDER_TOKEN);
  });

  it('shows a clear no-session state when the meta tag is absent', () => {
    setSessionMeta(null);
    const { mock } = installFetchMock(defaultApiHandler({}));
    render(App);
    expect(screen.getByRole('heading', { name: 'Not served by plind' })).toBeInTheDocument();
    expect(mock).not.toHaveBeenCalled();
  });

  it('surfaces 401 session rejection with actionable recovery text', async () => {
    setSessionMeta(TEST_TOKEN);
    installFetchMock(
      defaultApiHandler({
        status: () => errorResponse(401, 'unauthorized', 'Authorization header is missing or invalid'),
      }),
    );
    render(App);
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Session unauthorized (401)');
    expect(alert).toHaveTextContent('Restart plind and reopen this UI from the address it prints');
    expect(screen.getByRole('button', { name: 'Retry' })).toBeInTheDocument();
    waitForTokenSafe();
  });

  it('surfaces offline daemon errors and retries on demand', async () => {
    setSessionMeta(TEST_TOKEN);
    let fail = true;
    const { calls } = installFetchMock((url, init) => {
      if (fail) {
        throw new TypeError('Failed to fetch');
      }
      return defaultApiHandler({})(url, init);
    });
    render(App);
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Cannot reach plind');
    expect(alert).toHaveTextContent('Make sure the daemon is running');
    expect(screen.getByTestId('daemon-status-pill')).toHaveTextContent('Daemon unreachable');

    fail = false;
    const statusCallsBefore = callCount(calls, '/api/v1/status');
    await fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    expect(callCount(calls, '/api/v1/status')).toBe(statusCallsBefore + 1);
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('refresh button disables while loading and updates status', async () => {
    setSessionMeta(TEST_TOKEN);
    let version = '0.1.0-alpha.1';
    let releaseRefresh: (() => void) | null = null;
    const statusCalls: number[] = [];
    installFetchMock((url, init) => {
      if (url === '/api/v1/status' && (init.method ?? 'GET') === 'GET') {
        statusCalls.push(statusCalls.length + 1);
        if (statusCalls.length === 1) {
          return jsonResponse(makeStatus({ version }));
        }
        return new Promise<Response>((resolve) => {
          releaseRefresh = () => resolve(jsonResponse(makeStatus({ version })));
        });
      }
      return defaultApiHandler({})(url, init);
    });
    render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();

    version = '0.1.0-alpha.2';
    await fireEvent.click(screen.getByRole('button', { name: 'Refresh status' }));
    const refreshing = await screen.findByRole('button', { name: 'Refreshing…' });
    expect(refreshing).toBeDisabled();
    await waitFor(() => expect(releaseRefresh).not.toBeNull());
    releaseRefresh!();
    expect(await screen.findByText('Plin 0.1.0-alpha.2')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Refresh status' })).not.toBeDisabled();
  });
});

describe('controller navigation integration', () => {
  it('shows gamepad status and drives focus/activation/back from mocked Gamepad API', async () => {
    setSessionMeta(TEST_TOKEN);
    const buttons = Array.from({ length: 16 }, () => ({ pressed: false, value: 0 }));
    const pad = { connected: true, axes: [0, 0], buttons };
    vi.stubGlobal('navigator', { getGamepads: () => [pad] });
    installFetchMock(defaultApiHandler({}));
    render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    await waitFor(() =>
      expect(screen.getByTestId('gamepad-status')).toHaveTextContent('Controller connected (1)'),
    );

    // D-pad right moves focus from body to the first focusable tab.
    buttons[15] = { pressed: true, value: 1 };
    await waitFor(
      () => expect(document.activeElement?.textContent?.trim()).toBe('Dashboard'),
      { timeout: 1500 },
    );
    buttons[15] = { pressed: false, value: 0 };

    // A/Cross activates the focused tab.
    const displaysTab = screen.getByRole('button', { name: 'Displays' });
    displaysTab.focus();
    buttons[0] = { pressed: true, value: 1 };
    await waitFor(
      () => expect(screen.getByRole('heading', { name: 'Displays & profiles' })).toBeInTheDocument(),
      { timeout: 1500 },
    );
    buttons[0] = { pressed: false, value: 0 };

    // B/Circle clears focus.
    buttons[1] = { pressed: true, value: 1 };
    await waitFor(() => expect(document.activeElement).not.toBe(displaysTab), { timeout: 1500 });
    buttons[1] = { pressed: false, value: 0 };
  });
});

describe('setup guide and navigation', () => {
  it('navigates between panels and runs real refresh checks', async () => {
    setSessionMeta(TEST_TOKEN);
    const { calls } = installFetchMock(defaultApiHandler({}));
    render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Setup Guide' }));
    expect(await screen.findByRole('heading', { name: 'Setup guide' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: /Verify daemon & configuration/ })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: /Review display profiles and roles/ })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: /Optional Open Tables feed opt-in/ })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: /Export diagnostics/ })).toBeInTheDocument();
    expect(document.body.textContent).toContain('Config path:');

    const statusBefore = callCount(calls, '/api/v1/status');
    await fireEvent.click(screen.getByRole('button', { name: 'Recheck status' }));
    await waitFor(() => expect(callCount(calls, '/api/v1/status')).toBe(statusBefore + 1));

    await fireEvent.click(screen.getByRole('button', { name: 'Review Displays' }));
    expect(await screen.findByRole('heading', { name: 'Displays & profiles' })).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Setup Guide' }));
    await screen.findByRole('heading', { name: 'Setup guide' });
    await fireEvent.click(screen.getByRole('button', { name: 'Open Open Tables' }));
    expect(await screen.findByRole('heading', { name: 'Open Tables feed' })).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Setup Guide' }));
    await screen.findByRole('heading', { name: 'Setup guide' });
    await fireEvent.click(screen.getByRole('button', { name: 'Open Diagnostics' }));
    expect(await screen.findByRole('heading', { name: 'Diagnostics' })).toBeInTheDocument();
  });

  it('shows config warnings and empty states for invalid/empty profiles', async () => {
    setSessionMeta(TEST_TOKEN);
    installFetchMock(
      defaultApiHandler({
        profiles: () =>
          jsonResponse(
            makeProfiles({
              valid: false,
              config: {
                path: '$HOME/.config/plin/config.toml',
                exists: true,
                valid: false,
                default_profile: null,
                error: {
                  kind: 'validation',
                  message: 'profiles.cabinet.displays[0].role is invalid',
                  missing: false,
                },
              },
              default_profile: null,
              profiles: [],
            }),
          ),
      }),
    );
    render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Displays' }));
    expect(await screen.findByText('Configuration is not valid.')).toBeInTheDocument();
    expect(screen.getByText('profiles.cabinet.displays[0].role is invalid')).toBeInTheDocument();
    expect(screen.getByText('No display profiles configured')).toBeInTheDocument();
  });
});

describe('Open Tables feed', () => {
  it('is disabled by default, never auto-installs, and requires explicit policy opt-in', async () => {
    setSessionMeta(TEST_TOKEN);
    const { calls } = installFetchMock(defaultApiHandler({}));
    render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Tables' }));
    expect(await screen.findByRole('heading', { name: 'Open Tables feed' })).toBeInTheDocument();

    const enableButton = screen.getByRole('button', { name: 'Enable Open Tables' });
    expect(enableButton).toBeDisabled();
    const policy = screen.getByLabelText(/I have read and accept the Open Tables curation and automation policy/i);
    const automation = screen.getByLabelText(/Separately opt in to automatic installation and updates/i);
    expect(policy).not.toBeChecked();
    expect(automation).toBeDisabled();
    expect(screen.getByText('disabled by default')).toBeInTheDocument();
    expect(screen.getByTestId('installed-empty')).toBeInTheDocument();

    await fireEvent.click(policy);
    expect(enableButton).not.toBeDisabled();
    expect(automation).not.toBeDisabled();
    // No mutation happened just from checking the policy or changing views.
    expect(calls.every((call) => call.method === 'GET')).toBe(true);
    expect(calls.some((call) => call.url.includes('/feed/validate') || call.url.includes('/feed/install'))).toBe(false);
  });

  it('enables with accept_policy/automation and disables with CSRF/Authorization headers', async () => {
    setSessionMeta(TEST_TOKEN);
    let currentFeed = makeFeedDisabled();
    const base = defaultApiHandler({ feed: () => jsonResponse(currentFeed) });
    const { calls } = installFetchMock((url, init) => {
      const method = init.method ?? 'GET';
      if (url === '/api/v1/feed/enable' && method === 'POST') {
        const body = JSON.parse(String(init.body));
        currentFeed = makeFeedEnabled({ automation_enabled: Boolean(body.automation) });
        return jsonResponse(currentFeed);
      }
      if (url === '/api/v1/feed/disable' && method === 'POST') {
        currentFeed = makeFeedDisabled();
        return jsonResponse(currentFeed);
      }
      return base(url, init);
    });
    render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Tables' }));
    await screen.findByRole('heading', { name: 'Open Tables feed' });

    await fireEvent.click(screen.getByLabelText(/I have read and accept the Open Tables curation and automation policy/i));
    await fireEvent.click(screen.getByLabelText(/Separately opt in to automatic installation and updates/i));
    await fireEvent.click(screen.getByRole('button', { name: 'Enable Open Tables' }));

    await waitFor(() => expect(callCount(calls, '/api/v1/feed/enable', 'POST')).toBe(1));
    const enableCall = findCall(calls, '/api/v1/feed/enable', 'POST');
    expect(enableCall.headers.authorization).toBe(`Bearer ${TEST_TOKEN}`);
    expect(enableCall.headers['content-type']).toBe('application/json');
    expect(enableCall.headers['x-plin-csrf']).toBe('1');
    expect(enableCall.body).toEqual({ accept_policy: true, automation: true });

    expect(await screen.findByText('opted in')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Disable Open Tables' })).toBeInTheDocument();
    expect(screen.getByText(/Open Tables enabled with automatic installs\/updates opted in/)).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Disable Open Tables' }));
    await waitFor(() => expect(callCount(calls, '/api/v1/feed/disable', 'POST')).toBe(1));
    const disableCall = findCall(calls, '/api/v1/feed/disable', 'POST');
    expect(disableCall.headers.authorization).toBe(`Bearer ${TEST_TOKEN}`);
    expect(disableCall.headers['content-type']).toBe('application/json');
    expect(disableCall.headers['x-plin-csrf']).toBe('1');
    expect(disableCall.body).toEqual({});
    expect(await screen.findByRole('button', { name: 'Enable Open Tables' })).toBeInTheDocument();
    expect(screen.getByText('disabled by default')).toBeInTheDocument();
  });

  it('validates manifests, renders entries, and keeps install disabled until feed is enabled', async () => {
    setSessionMeta(TEST_TOKEN);
    const base = defaultApiHandler({});
    const { calls } = installFetchMock((url, init) => {
      if (url === '/api/v1/feed/validate' && init.method === 'POST') {
        return jsonResponse(makeValidate());
      }
      return base(url, init);
    });
    render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Tables' }));
    await screen.findByRole('heading', { name: 'Open Tables feed' });

    const validateButton = screen.getByRole('button', { name: 'Validate manifest' });
    expect(validateButton).toBeDisabled();
    const input = screen.getByLabelText('Manifest path');
    await fireEvent.input(input, { target: { value: '/home/player/feed/test-feed.json' } });
    expect(validateButton).not.toBeDisabled();
    await fireEvent.click(validateButton);

    await waitFor(() => expect(callCount(calls, '/api/v1/feed/validate', 'POST')).toBe(1));
    const validateCall = findCall(calls, '/api/v1/feed/validate', 'POST');
    expect(validateCall.headers.authorization).toBe(`Bearer ${TEST_TOKEN}`);
    expect(validateCall.headers['content-type']).toBe('application/json');
    expect(validateCall.headers['x-plin-csrf']).toBe('1');
    expect(validateCall.body).toEqual({ manifest_path: '/home/player/feed/test-feed.json' });

    expect(await screen.findByText('Manifest valid')).toBeInTheDocument();
    expect(screen.getByText(/test\.open-tables · version 1/)).toBeInTheDocument();
    expect(screen.getByText('Plin Demo Table')).toBeInTheDocument();
    expect(screen.getByText('Plin contributors')).toBeInTheDocument();
    expect(screen.getByText('CC-BY-4.0')).toBeInTheDocument();
    expect(screen.getByText('1.8 MiB')).toBeInTheDocument();
    expect(screen.getByText(/enable the feed above/i)).toBeInTheDocument();

    const installButton = screen.getByRole('button', { name: /Install org\.plin\.demo-table/i });
    expect(installButton).toBeDisabled();
    const links = screen.getAllByRole('link');
    const licenseLink = links.find((link) => link.textContent?.trim() === 'License text');
    expect(licenseLink).toBeDefined();
    expect(licenseLink).toHaveAttribute('href', 'https://example.org/plin-demo/license');
    expect(licenseLink).toHaveAttribute('target', '_blank');
    expect(licenseLink).toHaveAttribute('rel', 'noopener noreferrer');
    expect(callCount(calls, '/api/v1/feed/install', 'POST')).toBe(0);
  });

  it('shows validation errors as text', async () => {
    setSessionMeta(TEST_TOKEN);
    const base = defaultApiHandler({});
    installFetchMock((url, init) => {
      if (url === '/api/v1/feed/validate' && init.method === 'POST') {
        return errorResponse(400, 'invalid_signature', 'manifest signature verification failed');
      }
      return base(url, init);
    });
    render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Tables' }));
    await screen.findByRole('heading', { name: 'Open Tables feed' });
    await fireEvent.input(screen.getByLabelText('Manifest path'), {
      target: { value: '/tmp/tampered.json' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Validate manifest' }));
    const error = await screen.findByTestId('validation-error');
    expect(error).toHaveTextContent('Validation failed.');
    expect(error).toHaveTextContent('Request rejected (400).');
    expect(error).toHaveTextContent('manifest signature verification failed');
    expect(screen.queryByTestId('validation-summary')).not.toBeInTheDocument();
  });

  it('requires confirmation, sends auto:false, and displays install result and provenance', async () => {
    setSessionMeta(TEST_TOKEN);
    let feed = makeFeedEnabled({ automation_enabled: false });
    const base = defaultApiHandler({ feed: () => jsonResponse(feed) });
    const { calls } = installFetchMock((url, init) => {
      const method = init.method ?? 'GET';
      if (url === '/api/v1/feed/validate' && method === 'POST') {
        return jsonResponse(makeValidate());
      }
      if (url === '/api/v1/feed/install' && method === 'POST') {
        return jsonResponse(makeInstall());
      }
      return base(url, init);
    });
    render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Tables' }));
    await screen.findByRole('heading', { name: 'Open Tables feed' });
    await fireEvent.input(screen.getByLabelText('Manifest path'), {
      target: { value: '/home/player/feed/test-feed.json' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Validate manifest' }));
    await screen.findByText('Manifest valid');

    const installButton = screen.getByRole('button', { name: /Install org\.plin\.demo-table/i });
    expect(installButton).not.toBeDisabled();
    await fireEvent.click(installButton);
    expect(await screen.findByRole('group', { name: /Confirm install Plin Demo Table/ })).toBeInTheDocument();
    expect(callCount(calls, '/api/v1/feed/install', 'POST')).toBe(0);
    expect(screen.getByText(/auto: false/i)).toBeInTheDocument();

    const feedGetsBefore = callCount(calls, '/api/v1/feed');
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm install' }));
    await waitFor(() => expect(callCount(calls, '/api/v1/feed/install', 'POST')).toBe(1));
    const installCall = findCall(calls, '/api/v1/feed/install', 'POST');
    expect(installCall.headers.authorization).toBe(`Bearer ${TEST_TOKEN}`);
    expect(installCall.headers['content-type']).toBe('application/json');
    expect(installCall.headers['x-plin-csrf']).toBe('1');
    expect(installCall.body).toEqual({
      manifest_path: '/home/player/feed/test-feed.json',
      entry_id: 'org.plin.demo-table',
      auto: false,
    });

    const result = await screen.findByTestId('install-result');
    expect(result).toHaveTextContent('Installed org.plin.demo-table');
    expect(result).toHaveTextContent('1.8 MiB');
    expect(result).toHaveTextContent('demo-table-1.2.0.vpx');
    expect(result).toHaveTextContent('provenance/org.plin.demo-table.json');
    await waitFor(() => expect(callCount(calls, '/api/v1/feed')).toBe(feedGetsBefore + 1));
  });

  it('shows actionable install conflicts from the daemon', async () => {
    setSessionMeta(TEST_TOKEN);
    const base = defaultApiHandler({ feed: () => jsonResponse(makeFeedEnabled()) });
    installFetchMock((url, init) => {
      const method = init.method ?? 'GET';
      if (url === '/api/v1/feed/validate' && method === 'POST') {
        return jsonResponse(makeValidate());
      }
      if (url === '/api/v1/feed/install' && method === 'POST') {
        return errorResponse(409, 'feed_disabled', 'feed is disabled');
      }
      return base(url, init);
    });
    render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Tables' }));
    await screen.findByRole('heading', { name: 'Open Tables feed' });
    await fireEvent.input(screen.getByLabelText('Manifest path'), {
      target: { value: '/home/player/feed/test-feed.json' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Validate manifest' }));
    await screen.findByText('Manifest valid');
    await fireEvent.click(screen.getByRole('button', { name: /Install org\.plin\.demo-table/i }));
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm install' }));
    const installError = await screen.findByTestId('install-error');
    expect(installError).toHaveTextContent('Open Tables is disabled. Enable it explicitly before installing entries.');
    expect(screen.queryByTestId('install-result')).not.toBeInTheDocument();
  });
});

describe('XSS and unsafe URL handling', () => {
  it('renders untrusted titles, authors, attribution, errors, and paths as text with no unsafe links', async () => {
    setSessionMeta(TEST_TOKEN);
    const xssTitle = '<img src=x onerror="window.__xss=1">';
    const xssAuthor = '<script>window.__xss=2</script>';
    const xssAttribution = '<svg onload="window.__xss=3"></svg>';
    const xssPath = '/tmp/<img src=x onerror="window.__xss=4">.json';
    const maliciousEntry = {
      ...defaultEntry,
      id: 'org.plin.xss-entry',
      title: xssTitle,
      authors: [xssAuthor],
      attribution: xssAttribution,
      license: 'MIT<script>window.__xss=5</script>',
      license_url: 'javascript:alert(1)',
      evidence_url: 'data:text/html,<script>window.__xss=6</script>',
      source_url: 'https://safe.example/source?q=" onmouseover="alert(1)',
      download_url: 'vbscript:msgbox(1)',
    };
    const maliciousInstalled = {
      entry_id: 'org.plin.installed-xss',
      title: xssTitle,
      feed_id: 'test.open-tables',
      feed_version: 1,
      manifest_sha256: 'a'.repeat(64),
      version: '1.0.0',
      filename: 'xss.vpx',
      relative_path: 'org.plin.installed-xss/xss.vpx',
      sha256: 'b'.repeat(64),
      size_bytes: 1234,
      installed_at: '2026-12-18T12:00:00Z',
      attribution: xssAttribution,
      license: 'MIT',
      license_url: 'javascript:alert(2)',
      evidence_url: 'data:text/html,evil',
      source_url: 'https://safe.example/installed',
      authors: [xssAuthor],
      files: [{ filename: 'xss.vpx', role: 'table', sha256: 'b'.repeat(64), size_bytes: 1234 }],
      provenance_path: `/tmp/${xssPath}`,
    };
    const feed = makeFeedEnabled({ installed: [maliciousInstalled], installed_count: 1 });
    const base = defaultApiHandler({ feed: () => jsonResponse(feed) });
    installFetchMock((url, init) => {
      const method = init.method ?? 'GET';
      if (url === '/api/v1/feed/validate' && method === 'POST') {
        if (JSON.parse(String(init.body)).manifest_path === 'xss-error') {
          return errorResponse(400, 'invalid_request', `bad path ${xssPath} <img src=x onerror="window.__xss=7">`);
        }
        return jsonResponse(
          makeValidate({
            manifest_path: xssPath,
            entry_summaries: [maliciousEntry],
          }),
        );
      }
      return base(url, init);
    });
    const { container } = render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Tables' }));
    await screen.findByRole('heading', { name: 'Open Tables feed' });

    // Installed entry XSS fields render as text.
    expect(screen.getAllByText(xssTitle).length).toBeGreaterThan(0);
    expect(screen.getByText(xssAttribution)).toBeInTheDocument();
    expect(screen.getAllByText(/xss\.vpx/).length).toBeGreaterThan(0);

    await fireEvent.input(screen.getByLabelText('Manifest path'), {
      target: { value: xssPath },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Validate manifest' }));
    await screen.findByText('Manifest valid');
    expect(screen.getAllByText(xssTitle).length).toBeGreaterThan(0);
    expect(screen.getAllByText(xssAuthor).length).toBeGreaterThan(0);
    expect(screen.getAllByText(xssAttribution).length).toBeGreaterThan(0);
    expect(container.textContent).toContain(xssPath);
    expect(container.textContent).toContain('MIT<script>window.__xss=5</script>');

    // Safe URL is normalized and opens safely; unsafe URLs are not anchors.
    const links = Array.from(container.querySelectorAll('a'));
    expect(links.length).toBeGreaterThan(0);
    for (const link of links) {
      const href = link.getAttribute('href') ?? '';
      expect(href.startsWith('http://') || href.startsWith('https://')).toBe(true);
      expect(link.getAttribute('target')).toBe('_blank');
      expect(link.getAttribute('rel')).toBe('noopener noreferrer');
    }
    const safeLinks = links.filter((link) => link.getAttribute('href')?.includes('https://safe.example/source'));
    expect(safeLinks.length).toBeGreaterThan(0);
    expect(safeLinks[0].textContent?.trim()).toBe('Source');
    expect(screen.getAllByTestId('unsafe-link').length).toBeGreaterThan(0);
    expect(container.querySelector('a[href^="javascript" i]')).toBeNull();
    expect(container.querySelector('a[href^="data:" i]')).toBeNull();
    expect(container.querySelector('a[href^="vbscript:" i]')).toBeNull();
    expect(container.querySelectorAll('script')).toHaveLength(0);
    expect(container.querySelector('[onerror], [onload], [onmouseover]')).toBeNull();
    expect(container.querySelectorAll('img')).toHaveLength(1);
    expect(container.querySelector('img')?.getAttribute('src')).toBe('/favicon.svg');

    // Error responses with XSS payloads also render as text.
    await fireEvent.input(screen.getByLabelText('Manifest path'), { target: { value: 'xss-error' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Validate manifest' }));
    const error = await screen.findByTestId('validation-error');
    expect(error.textContent).toContain(xssPath);
    expect(error.textContent).toContain('<img src=x onerror="window.__xss=7">');
    expect(container.querySelector('[onerror]')).toBeNull();
    expect((window as unknown as Record<string, unknown>).__xss).toBeUndefined();
  });
});

describe('diagnostics', () => {
  it('exports a redacted local archive and supports copying the path', async () => {
    setSessionMeta(TEST_TOKEN);
    const base = defaultApiHandler({});
    const exportResult = makeExport();
    const { calls } = installFetchMock((url, init) => {
      if (url === '/api/v1/diagnostics/export' && init.method === 'POST') {
        return jsonResponse(exportResult);
      }
      return base(url, init);
    });
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText },
      configurable: true,
    });
    render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Diagnostics' }));
    await screen.findByRole('heading', { name: 'Diagnostics' });
    expect(screen.getByText('plind.log')).toBeInTheDocument();
    expect(screen.getByText(/Local redacted support bundle/i)).toBeInTheDocument();
    expect(screen.getByText(/Nothing is uploaded and no network request is made/i)).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Export diagnostics archive' }));
    await waitFor(() => expect(callCount(calls, '/api/v1/diagnostics/export', 'POST')).toBe(1));
    const exportCall = findCall(calls, '/api/v1/diagnostics/export', 'POST');
    expect(exportCall.headers.authorization).toBe(`Bearer ${TEST_TOKEN}`);
    expect(exportCall.headers['content-type']).toBe('application/json');
    expect(exportCall.headers['x-plin-csrf']).toBe('1');
    expect(exportCall.body).toEqual({});

    const result = await screen.findByTestId('export-result');
    expect(result).toHaveTextContent(exportResult.path);
    expect(result).toHaveTextContent('24.0 KiB');
    expect(result).toHaveTextContent(exportResult.sha256);
    expect(result).toHaveTextContent('config.redacted.toml');

    await fireEvent.click(screen.getByRole('button', { name: 'Copy path' }));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(exportResult.path));
    expect(await screen.findByTestId('copy-status')).toHaveTextContent('Archive path copied to clipboard.');
  });

  it('shows export errors with a retry path', async () => {
    setSessionMeta(TEST_TOKEN);
    const base = defaultApiHandler({ diagnostics: () => jsonResponse(makeDiagnostics()) });
    installFetchMock((url, init) => {
      if (url === '/api/v1/diagnostics/export' && init.method === 'POST') {
        return errorResponse(500, 'diagnostics_failed', 'failed to write archive');
      }
      return base(url, init);
    });
    render(App);
    expect(await screen.findByText('Plin 0.1.0-alpha.1')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Diagnostics' }));
    await screen.findByRole('heading', { name: 'Diagnostics' });
    await fireEvent.click(screen.getByRole('button', { name: 'Export diagnostics archive' }));
    const error = await screen.findByTestId('export-error');
    expect(error).toHaveTextContent('Export failed.');
    expect(error).toHaveTextContent('plind reported an internal error (500).');
    expect(error).toHaveTextContent('failed to write archive');
    expect(screen.getByRole('button', { name: 'Export diagnostics archive' })).not.toBeDisabled();
  });
});
