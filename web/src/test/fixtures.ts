import { vi } from 'vitest';
import { resetSessionCache } from '../lib/session';
import type {
  DiagnosticsExport,
  DiagnosticsSummary,
  FeedEntrySummary,
  FeedInstallResponse,
  FeedResponse,
  FeedValidateResponse,
  ProfilesResponse,
  StatusResponse,
} from '../lib/types';

export const TEST_TOKEN = '0123456789abcdef'.repeat(4);
export const PLACEHOLDER_TOKEN = '__PLIN_TOKEN__';

export function setSessionMeta(content: string | null = TEST_TOKEN): void {
  document.head.querySelectorAll('meta[name="plin-session"]').forEach((node) => node.remove());
  if (content !== null) {
    const meta = document.createElement('meta');
    meta.setAttribute('name', 'plin-session');
    meta.setAttribute('content', content);
    document.head.appendChild(meta);
  }
  resetSessionCache();
}

export function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

export function errorResponse(status: number, code: string, message: string): Response {
  return jsonResponse({ error: { code, message } }, status);
}

export const defaultEntry: FeedEntrySummary = {
  id: 'org.plin.demo-table',
  title: 'Plin Demo Table',
  authors: ['Plin contributors'],
  license: 'CC-BY-4.0',
  license_url: 'https://example.org/plin-demo/license',
  evidence_url: 'https://example.org/plin-demo/redistribution-evidence',
  source_url: 'https://example.org/plin-demo/source',
  download_url: 'https://example.org/plin-demo/demo-table-1.2.0.vpx',
  sha256: '0123456789abcdef'.repeat(4),
  size_bytes: 1843200,
  version: '1.2.0',
  rom_free: true,
  automation_allowed: true,
  redistribution_allowed: true,
  third_party_assets_cleared: true,
  attribution: 'Plin Demo Table by Plin contributors, CC-BY-4.0',
  compatibility: {
    runtime: 'vpx109',
    min_runtime_version: '10.9.0',
    required_plugins: [],
  },
  installed: false,
  installed_version: null,
};

export function makeStatus(overrides: Partial<StatusResponse> = {}): StatusResponse {
  const base: StatusResponse = {
    schema: 1,
    status: 'ok',
    version: '0.1.0-alpha.1',
    pid: 4321,
    uptime_seconds: 3725,
    config: {
      path: '$HOME/.config/plin/config.toml',
      exists: true,
      valid: true,
      default_profile: 'cabinet',
    },
    profiles: [
      {
        name: 'cabinet',
        default: true,
        match_displays: ['edid:sha256:eba8cb543fd889225926a1c4bc72c674e259e49f135bce1c106baf3a5586208a'],
        match_displays_count: 1,
        displays: [
          {
            id: 'edid:sha256:eba8cb543fd889225926a1c4bc72c674e259e49f135bce1c106baf3a5586208a',
            connector_hint: 'DP-1',
            role: 'playfield',
            mode: { width: 1080, height: 1920, refresh: 120, depth: 32 },
            fullscreen: 'borderless',
            output_mode: null,
            rect: null,
            scale: 1.0,
            os_rotation: 'normal',
            render_rotation: 90,
          },
        ],
        display_count: 1,
        role_summary: [{ role: 'playfield', connector_hint: 'DP-1' }],
        audio: {
          playfield_sink: 'alsa_output.usb-xxx.analog-surround-71',
          backglass_sink: '',
          playfield_mode: 'ssf',
          haptic_sink: '',
          volume: { playfield: 100, backglass: 100, haptic: 100 },
        },
        input: {
          controller_profile: 'standard-gamepad',
          use_steam_input: false,
          nudge: null,
        },
        dof: { enabled: false, safety_all_off_on_exit: true },
        table_override_count: 0,
      },
    ],
    default_profile: 'cabinet',
    session: {
      http_host: '127.0.0.1',
      listen_addr: '127.0.0.1',
      http_port: 45678,
      runtime_dir: '/run/user/1000/plin',
      unix_socket: '/run/user/1000/plin/plind.sock',
      state_file: '/run/user/1000/plin/plind.json',
      started_at: '2026-12-18T12:00:00Z',
      transports: ['http', 'unix'],
      auth: 'bearer',
      pid: 4321,
    },
    runtime: {
      configured_id: 'vpx-10.9.0-7328-plin.1',
      active_id: 'vpx-10.9.0-7328-plin.1',
      installed: ['vpx-10.9.0-7328-plin.1'],
      installed_count: 1,
      error: null,
    },
    feed: {
      enabled: false,
      automation_enabled: false,
      policy_accepted: false,
      installed_count: 0,
      accepted_feed_versions: {},
    },
    launch: {
      active: null,
      last_report: {
        launch_id: 'launch-1',
        state: 'RETURN',
        success: true,
        cancelled: false,
        timed_out: false,
        started_at: '2026-12-18T11:55:00Z',
        finished_at: '2026-12-18T11:56:00Z',
        table_id: 'vps:1',
        table_path: '/home/player/tables/demo.vpx',
        profile: 'cabinet',
        runtime_id: 'vpx-10.9.0-7328-plin.1',
        exit_code: 0,
        signal: null,
        error_summary: null,
        report_path: null,
      },
      history_count: 1,
    },
    web_ui: { enabled: true },
  };
  return { ...base, ...overrides };
}

export const defaultProfile: ProfilesResponse['profiles'][number] = {
  name: 'cabinet',
  default: true,
  match_displays: [
    'edid:sha256:eba8cb543fd889225926a1c4bc72c674e259e49f135bce1c106baf3a5586208a',
  ],
  match_displays_count: 1,
  displays: [
    {
      id: 'edid:sha256:eba8cb543fd889225926a1c4bc72c674e259e49f135bce1c106baf3a5586208a',
      connector_hint: 'DP-1',
      role: 'playfield',
      mode: { width: 1080, height: 1920, refresh: 120, depth: 32 },
      fullscreen: 'borderless',
      output_mode: null,
      rect: null,
      scale: 1.0,
      os_rotation: 'normal',
      render_rotation: 90,
    },
    {
      id: 'edid:sha256:765ef17b0934b5f93b2706126df59a5332f120def7299b28a1cf2e02fa3820ef',
      connector_hint: 'HDMI-A-1',
      role: 'backglass',
      mode: { width: 1920, height: 1080, refresh: 60, depth: 32 },
      fullscreen: 'borderless',
      output_mode: 'floating',
      rect: null,
      scale: 1.0,
      os_rotation: 'normal',
      render_rotation: 0,
    },
    {
      id: 'edid:sha256:1794aa4576dabcdd267fde7041f17355390647212fa80b360ee546992436d07d',
      connector_hint: 'DP-2',
      role: 'dmd',
      mode: { width: 1024, height: 768, refresh: 60, depth: 32 },
      fullscreen: 'windowed',
      output_mode: 'floating',
      rect: { x: 148, y: 64, width: 728, height: 640 },
      scale: 1.0,
      os_rotation: 'normal',
      render_rotation: 0,
    },
  ],
  display_count: 3,
  role_summary: [
    { role: 'playfield', connector_hint: 'DP-1' },
    { role: 'backglass', connector_hint: 'HDMI-A-1' },
    { role: 'dmd', connector_hint: 'DP-2' },
  ],
  audio: {
    playfield_sink: 'alsa_output.usb-xxx.analog-surround-71',
    backglass_sink: '',
    playfield_mode: 'ssf',
    haptic_sink: '',
    volume: { playfield: 100, backglass: 95, haptic: 100 },
  },
  input: {
    controller_profile: 'standard-gamepad',
    use_steam_input: false,
    nudge: { sensor: 'pinscape-pico-opd', cabinet_weight_kg: 90 },
  },
  dof: { enabled: false, safety_all_off_on_exit: true },
  table_override_count: 1,
};

export function makeProfiles(overrides: Partial<ProfilesResponse> = {}): ProfilesResponse {
  const base: ProfilesResponse = {
    schema: 1,
    config_path: '$HOME/.config/plin/config.toml',
    valid: true,
    config: {
      path: '$HOME/.config/plin/config.toml',
      exists: true,
      valid: true,
      default_profile: 'cabinet',
    },
    default_profile: 'cabinet',
    profiles: [defaultProfile, { ...defaultProfile, name: 'desktop-demo', default: false, displays: [], display_count: 0, match_displays: [], match_displays_count: 0, role_summary: [], table_override_count: 0 }],
  };
  return { ...base, ...overrides };
}

export function makeFeedDisabled(overrides: Partial<FeedResponse> = {}): FeedResponse {
  const base: FeedResponse = {
    schema: 1,
    data_dir: '$HOME/.local/share/plin',
    enabled: false,
    automation_enabled: false,
    policy_accepted: false,
    accepted_policy_at: null,
    accepted_feed_versions: {},
    installed: [],
    installed_count: 0,
    trusted_keys: [{ key_id: 'plin-feed-2026-01', test_only: false }],
    keys_source: 'embedded-production',
  };
  return { ...base, ...overrides };
}

export function makeFeedEnabled(overrides: Partial<FeedResponse> = {}): FeedResponse {
  return makeFeedDisabled({
    enabled: true,
    automation_enabled: false,
    policy_accepted: true,
    accepted_policy_at: '2026-12-18T12:30:00Z',
    ...overrides,
  });
}

export function makeValidate(overrides: Partial<FeedValidateResponse> = {}): FeedValidateResponse {
  return {
    valid: true,
    manifest_path: '/home/player/feed/test-feed.json',
    feed_id: 'test.open-tables',
    feed_version: 1,
    generated_at: '2026-12-18T12:00:00Z',
    entries: 1,
    entry_summaries: [defaultEntry],
    manifest_sha256: 'abcdef0123456789'.repeat(4),
    signatures: [{ key_id: 'test-feed-key-2026-01', algorithm: 'ed25519' }],
    ...overrides,
  };
}

export function makeInstall(overrides: Partial<FeedInstallResponse> = {}): FeedInstallResponse {
  return {
    installed: true,
    entry_id: 'org.plin.demo-table',
    feed_id: 'test.open-tables',
    feed_version: 1,
    manifest_sha256: 'abcdef0123456789'.repeat(4),
    version: '1.2.0',
    filename: 'demo-table-1.2.0.vpx',
    path: '/home/player/.local/share/plin/library/open-tables/org.plin.demo-table/demo-table-1.2.0.vpx',
    provenance_path:
      '/home/player/.local/share/plin/feed/provenance/org.plin.demo-table.json',
    installed_at: '2026-12-18T12:35:00Z',
    sha256: '0123456789abcdef'.repeat(4),
    size_bytes: 1843200,
    attribution: 'Plin Demo Table by Plin contributors, CC-BY-4.0',
    license: 'CC-BY-4.0',
    ...overrides,
  };
}

export function makeDiagnostics(
  overrides: Partial<DiagnosticsSummary> = {},
): DiagnosticsSummary {
  return {
    schema: 1,
    plin_version: '0.1.0-alpha.1',
    config_path: '$HOME/.config/plin/config.toml',
    config_exists: true,
    config_valid: true,
    config_error: null,
    data_dir: '$HOME/.local/share/plin',
    logs: [
      { name: 'plind.log', size_bytes: 2048 },
      { name: 'launch-1.log', size_bytes: 512 },
    ],
    exports_dir: '$HOME/.local/share/plin/exports',
    exports_count: 1,
    latest_export: '$HOME/.local/share/plin/exports/diagnostics-1.tar.gz',
    feed_enabled: false,
    feed_installed_count: 0,
    launch_history_count: 1,
    redaction: true,
    ...overrides,
  };
}

export function makeExport(overrides: Partial<DiagnosticsExport> = {}): DiagnosticsExport {
  return {
    schema: 1,
    path: '/home/player/.local/share/plin/exports/diagnostics-20261218-123600.tar.gz',
    sha256: 'fedcba9876543210'.repeat(4),
    size_bytes: 24576,
    created_at: '2026-12-18T12:36:00Z',
    entries: ['manifest.json', 'versions.json', 'config.redacted.toml', 'logs/plind.log'],
    ...overrides,
  };
}

type FetchHandler = (url: string, init: RequestInit) => Response | Promise<Response>;

export interface FetchCall {
  url: string;
  method: string;
  headers: Record<string, string>;
  body: unknown;
}

export function installFetchMock(handler: FetchHandler) {
  const calls: FetchCall[] = [];
  const fn = vi.fn(async (input: RequestInfo | URL, init: RequestInit = {}) => {
    const url = String(input);
    const method = init.method ?? 'GET';
    const headers: Record<string, string> = {};
    if (init.headers && !Array.isArray(init.headers) && !(init.headers instanceof Headers)) {
      for (const [key, value] of Object.entries(init.headers as Record<string, string>)) {
        headers[key.toLowerCase()] = value;
      }
    } else if (init.headers instanceof Headers) {
      init.headers.forEach((value, key) => {
        headers[key.toLowerCase()] = value;
      });
    }
    let body: unknown = undefined;
    if (typeof init.body === 'string' && init.body.length > 0) {
      try {
        body = JSON.parse(init.body);
      } catch {
        body = init.body;
      }
    }
    calls.push({ url, method, headers, body });
    const response = await handler(url, init);
    return response;
  });
  vi.stubGlobal('fetch', fn);
  return { mock: fn, calls };
}

export function defaultApiHandler(responses: {
  status?: () => Response;
  profiles?: () => Response;
  feed?: () => Response;
  diagnostics?: () => Response;
}): FetchHandler {
  return (url, init) => {
    const method = init.method ?? 'GET';
    if (method === 'GET' && url === '/api/v1/status') {
      return responses.status ? responses.status() : jsonResponse(makeStatus());
    }
    if (method === 'GET' && url === '/api/v1/profiles') {
      return responses.profiles ? responses.profiles() : jsonResponse(makeProfiles());
    }
    if (method === 'GET' && url === '/api/v1/feed') {
      return responses.feed ? responses.feed() : jsonResponse(makeFeedDisabled());
    }
    if (method === 'GET' && url === '/api/v1/diagnostics') {
      return responses.diagnostics ? responses.diagnostics() : jsonResponse(makeDiagnostics());
    }
    return errorResponse(404, 'not_found', `unexpected ${method} ${url}`);
  };
}
