import { getSessionToken } from './session';
import type {
  ApiErrorBody,
  DiagnosticsExport,
  DiagnosticsSummary,
  FeedInstallResponse,
  FeedResponse,
  FeedValidateResponse,
  ProfilesResponse,
  StatusResponse,
} from './types';

export class ApiError extends Error {
  readonly code: string;
  readonly status: number | null;

  constructor(code: string, message: string, status: number | null = null) {
    super(message);
    this.name = 'ApiError';
    this.code = code;
    this.status = status;
  }
}

export function errorMessage(error: unknown): string {
  if (error instanceof ApiError) {
    return error.message;
  }
  if (error instanceof Error && error.message) {
    return error.message;
  }
  return 'An unexpected error occurred. Refresh the page and try again.';
}

export function friendlyHttpError(status: number, code: string, serverMessage: string): ApiError {
  const detail = serverMessage.trim();
  const suffix = detail ? ` ${detail}` : '';
  if (status === 401) {
    return new ApiError(
      code || 'unauthorized',
      `Session unauthorized (401).${suffix} Restart plind and reopen this UI from the address it prints.`,
      401,
    );
  }
  if (status === 403) {
    if (code === 'csrf_required') {
      return new ApiError(
        code,
        `Request blocked (403).${suffix} Reload the UI from plind so it can send the CSRF header.`,
        403,
      );
    }
    return new ApiError(
      code || 'forbidden',
      `Request forbidden (403).${suffix} Open the UI from a loopback address printed by plind.`,
      403,
    );
  }
  if (status === 409) {
    if (code === 'feed_disabled') {
      return new ApiError(
        code,
        'Open Tables is disabled. Enable it explicitly before installing entries.',
        409,
      );
    }
    if (code === 'automation_disabled') {
      return new ApiError(
        code,
        'Automatic installation is disabled. Keep automation off or explicitly opt in before using automation.',
        409,
      );
    }
    return new ApiError(
      code || 'conflict',
      `Conflict (409).${suffix} Refresh the panel and try again.`,
      409,
    );
  }
  if (status === 400) {
    if (code === 'policy_not_accepted') {
      return new ApiError(
        code,
        'Review and accept the Open Tables policy before enabling the feed.',
        400,
      );
    }
    return new ApiError(
      code || 'invalid_request',
      `Request rejected (400).${suffix}`,
      400,
    );
  }
  if (status === 404) {
    return new ApiError(
      code || 'not_found',
      `Not found (404).${suffix} Refresh and try again.`,
      404,
    );
  }
  if (status >= 500) {
    return new ApiError(
      code || 'server_error',
      `plind reported an internal error (${status}).${suffix} Check the Diagnostics view or daemon logs.`,
      status,
    );
  }
  return new ApiError(
    code || 'request_failed',
    detail ? `Request failed (${status}): ${detail}` : `Request failed (${status}).`,
    status,
  );
}

interface RequestOptions {
  method?: 'GET' | 'POST';
  body?: unknown;
}

async function request<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const token = getSessionToken();
  if (!token) {
    throw new ApiError(
      'no_session',
      'Not served by plind. Start plind with --web-dir web/dist and open the loopback URL it prints.',
    );
  }
  const method = options.method ?? 'GET';
  const headers: Record<string, string> = {
    Accept: 'application/json',
    Authorization: `Bearer ${token}`,
  };
  let body: string | undefined;
  if (method !== 'GET') {
    headers['Content-Type'] = 'application/json';
    headers['X-Plin-CSRF'] = '1';
    body = JSON.stringify(options.body ?? {});
  }

  let response: Response;
  try {
    response = await fetch(path, { method, headers, body, credentials: 'same-origin' });
  } catch {
    throw new ApiError(
      'network_error',
      'Cannot reach plind. Make sure the daemon is running, then use Refresh to try again.',
      null,
    );
  }

  const text = await response.text();
  let payload: unknown = null;
  if (text) {
    try {
      payload = JSON.parse(text);
    } catch {
      payload = null;
    }
  }

  if (!response.ok) {
    const errorPayload = payload as Partial<ApiErrorBody> | null;
    const code =
      errorPayload && typeof errorPayload.error?.code === 'string'
        ? errorPayload.error.code
        : `http_${response.status}`;
    const message =
      errorPayload && typeof errorPayload.error?.message === 'string'
        ? errorPayload.error.message
        : `HTTP ${response.status}`;
    throw friendlyHttpError(response.status, code, message);
  }

  if (payload === null) {
    throw new ApiError(
      'invalid_response',
      `Unexpected response from plind (HTTP ${response.status}). Refresh and try again.`,
      response.status,
    );
  }
  return payload as T;
}

export function getStatus(): Promise<StatusResponse> {
  return request<StatusResponse>('/api/v1/status');
}

export function getProfiles(): Promise<ProfilesResponse> {
  return request<ProfilesResponse>('/api/v1/profiles');
}

export function getFeed(): Promise<FeedResponse> {
  return request<FeedResponse>('/api/v1/feed');
}

export function enableFeed(acceptPolicy: boolean, automation: boolean): Promise<FeedResponse> {
  return request<FeedResponse>('/api/v1/feed/enable', {
    method: 'POST',
    body: { accept_policy: acceptPolicy, automation },
  });
}

export function disableFeed(): Promise<FeedResponse> {
  return request<FeedResponse>('/api/v1/feed/disable', {
    method: 'POST',
    body: {},
  });
}

export function validateFeed(manifestPath: string): Promise<FeedValidateResponse> {
  return request<FeedValidateResponse>('/api/v1/feed/validate', {
    method: 'POST',
    body: { manifest_path: manifestPath },
  });
}

export function installFeed(manifestPath: string, entryId: string): Promise<FeedInstallResponse> {
  return request<FeedInstallResponse>('/api/v1/feed/install', {
    method: 'POST',
    body: { manifest_path: manifestPath, entry_id: entryId, auto: false },
  });
}

export function getDiagnostics(): Promise<DiagnosticsSummary> {
  return request<DiagnosticsSummary>('/api/v1/diagnostics');
}

export function exportDiagnostics(): Promise<DiagnosticsExport> {
  return request<DiagnosticsExport>('/api/v1/diagnostics/export', {
    method: 'POST',
    body: {},
  });
}
