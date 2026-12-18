<script lang="ts">
  import type { StatusResponse } from '../lib/types';
  import { formatUptime } from '../lib/safeUrl';

  interface Props {
    status: StatusResponse | null;
    loading: boolean;
    error: string | null;
    onRefresh: () => void | Promise<void>;
    onNavigate: (view: 'setup' | 'profiles' | 'feed' | 'diagnostics') => void;
  }

  let { status, loading, error, onRefresh, onNavigate }: Props = $props();

  const lastLaunch = $derived(status?.launch?.last_report ?? null);
  const activeLaunch = $derived(status?.launch?.active ?? null);
</script>

<section class="view" aria-labelledby="dashboard-title">
  <div class="view-header">
    <div>
      <p class="eyebrow">System overview</p>
      <h2 id="dashboard-title">Dashboard</h2>
    </div>
    <button
      type="button"
      class="button button--secondary"
      data-gamepad-focusable
      disabled={loading}
      onclick={() => void onRefresh()}
    >
      {loading ? 'Refreshing…' : 'Refresh status'}
    </button>
  </div>

  {#if error}
    <div class="banner banner--error" role="alert">
      <p>
        <strong>Could not refresh status.</strong>
        {error}
      </p>
      <button
        type="button"
        class="button button--secondary"
        data-gamepad-focusable
        onclick={() => void onRefresh()}
      >
        Retry
      </button>
    </div>
  {/if}

  {#if !status && loading}
    <div class="panel loading-panel" role="status" aria-live="polite">
      <span class="spinner" aria-hidden="true"></span>
      Loading daemon status…
    </div>
  {:else if !status}
    <div class="panel empty-panel">
      <h3>No daemon status yet</h3>
      <p>
        Plin could not load state from the daemon. Check that plind is running, then refresh this
        view.
      </p>
    </div>
  {:else}
    <div class="dashboard-grid">
      <section class="panel" aria-labelledby="overview-heading">
        <h3 id="overview-heading">Plin &amp; daemon</h3>
        <dl class="detail-list">
          <div>
            <dt>Version</dt>
            <dd>Plin {status.version}</dd>
          </div>
          <div>
            <dt>Daemon status</dt>
            <dd>
              <span class="badge badge--ok">{status.status}</span>
              <span class="muted">PID {status.pid}</span>
            </dd>
          </div>
          <div>
            <dt>Uptime</dt>
            <dd>{formatUptime(status.uptime_seconds)}</dd>
          </div>
          <div>
            <dt>Web UI serving</dt>
            <dd>
              {#if status.web_ui?.enabled}
                <span class="badge badge--ok">enabled</span>
              {:else}
                <span class="badge">API only</span>
              {/if}
            </dd>
          </div>
          <div>
            <dt>Authentication</dt>
            <dd>
              {status.session.auth === 'bearer' ? 'Per-session bearer token' : status.session.auth}
              <span class="muted">(token hidden, never stored)</span>
            </dd>
          </div>
        </dl>
      </section>

      <section class="panel" aria-labelledby="config-heading">
        <h3 id="config-heading">Configuration</h3>
        <dl class="detail-list">
          <div>
            <dt>Config path</dt>
            <dd><code class="path-text">{status.config.path}</code></dd>
          </div>
          <div>
            <dt>Status</dt>
            <dd>
              {#if status.config.valid}
                <span class="badge badge--ok">valid</span>
              {:else}
                <span class="badge badge--error">invalid</span>
              {/if}
              <span class="muted">{status.config.exists ? 'file present' : 'file missing'}</span>
            </dd>
          </div>
          <div>
            <dt>Default profile</dt>
            <dd>
              {#if status.default_profile}
                <span class="badge badge--accent">{status.default_profile}</span>
              {:else}
                <span class="muted">none selected</span>
              {/if}
            </dd>
          </div>
          <div>
            <dt>Configured profiles</dt>
            <dd>
              {status.profiles.length}
              {#if status.profiles.length > 0}
                <span class="muted">({status.profiles.map((profile) => profile.name).join(', ')})</span>
              {/if}
            </dd>
          </div>
        </dl>
        {#if !status.config.valid && status.config.error}
          <p class="inline-error" role="alert">
            {status.config.error.message}
          </p>
          <button
            type="button"
            class="button button--secondary"
            data-gamepad-focusable
            onclick={() => onNavigate('setup')}
          >
            Open setup checklist
          </button>
        {/if}
      </section>

      <section class="panel" aria-labelledby="session-heading">
        <h3 id="session-heading">Session</h3>
        <dl class="detail-list">
          <div>
            <dt>HTTP endpoint</dt>
            <dd><code class="path-text">http://{status.session.http_host}:{status.session.http_port}</code></dd>
          </div>
          <div>
            <dt>Transports</dt>
            <dd>{status.session.transports.join(', ')}</dd>
          </div>
          <div>
            <dt>Unix socket</dt>
            <dd><code class="path-text">{status.session.unix_socket}</code></dd>
          </div>
          <div>
            <dt>Runtime directory</dt>
            <dd><code class="path-text">{status.session.runtime_dir}</code></dd>
          </div>
          <div>
            <dt>State file</dt>
            <dd><code class="path-text">{status.session.state_file}</code></dd>
          </div>
          <div>
            <dt>Started at</dt>
            <dd>{status.session.started_at}</dd>
          </div>
        </dl>
        <p class="muted small">
          Loopback only. The bearer token is read from the daemon-served meta tag and is never
          displayed, logged, or kept in browser storage.
        </p>
      </section>

      <section class="panel" aria-labelledby="runtime-heading">
        <h3 id="runtime-heading">Runtime</h3>
        <dl class="detail-list">
          <div>
            <dt>Active runtime</dt>
            <dd>
              {#if status.runtime.active_id}
                <span class="badge badge--ok">{status.runtime.active_id}</span>
              {:else}
                <span class="muted">no active runtime</span>
              {/if}
            </dd>
          </div>
          <div>
            <dt>Configured runtime</dt>
            <dd>{status.runtime.configured_id ?? 'not configured'}</dd>
          </div>
          <div>
            <dt>Installed runtimes</dt>
            <dd>
              {status.runtime.installed_count}
              {#if status.runtime.installed.length > 0}
                <span class="muted">({status.runtime.installed.join(', ')})</span>
              {/if}
            </dd>
          </div>
        </dl>
        {#if status.runtime.error}
          <p class="inline-error" role="alert">{status.runtime.error}</p>
        {/if}
      </section>

      <section class="panel" aria-labelledby="feed-summary-heading">
        <h3 id="feed-summary-heading">Open Tables feed</h3>
        <dl class="detail-list">
          <div>
            <dt>Feed state</dt>
            <dd>
              {#if status.feed.enabled}
                <span class="badge badge--ok">enabled</span>
              {:else}
                <span class="badge">disabled (default)</span>
              {/if}
            </dd>
          </div>
          <div>
            <dt>Automation</dt>
            <dd>
              {#if status.feed.enabled}
                {status.feed.automation_enabled ? 'opted in' : 'off (manual installs only)'}
              {:else}
                <span class="muted">n/a — feed off</span>
              {/if}
            </dd>
          </div>
          <div>
            <dt>Policy</dt>
            <dd>
              {status.feed.policy_accepted ? 'accepted' : 'not accepted'}
            </dd>
          </div>
          <div>
            <dt>Installed entries</dt>
            <dd>{status.feed.installed_count ?? 0}</dd>
          </div>
        </dl>
        {#if status.feed.error}
          <p class="inline-error" role="alert">{status.feed.error.message}</p>
        {/if}
        <button
          type="button"
          class="button button--secondary"
          data-gamepad-focusable
          onclick={() => onNavigate('feed')}
        >
          Open Open Tables panel
        </button>
      </section>

      <section class="panel" aria-labelledby="launch-heading">
        <h3 id="launch-heading">Launch status</h3>
        {#if activeLaunch}
          <div class="launch-card" data-testid="active-launch">
            <p>
              <span class="badge badge--accent">{activeLaunch.state}</span>
              <strong>{activeLaunch.table_id}</strong>
            </p>
            <dl class="detail-list">
              <div>
                <dt>Launch ID</dt>
                <dd><code>{activeLaunch.launch_id}</code></dd>
              </div>
              <div>
                <dt>Profile</dt>
                <dd>{activeLaunch.profile}</dd>
              </div>
              <div>
                <dt>Started</dt>
                <dd>{activeLaunch.started_at}</dd>
              </div>
            </dl>
          </div>
        {:else}
          <p class="muted" data-testid="active-launch-none">No active launch.</p>
        {/if}

        {#if lastLaunch}
          <div class="launch-card" data-testid="last-launch">
            <h4>Last launch</h4>
            <p>
              <span class="badge" class:badge--ok={lastLaunch.success} class:badge--error={!lastLaunch.success}>
                {lastLaunch.state}
              </span>
              <strong>{lastLaunch.table_id}</strong>
              <span class="muted">{lastLaunch.success ? 'succeeded' : 'did not succeed'}</span>
            </p>
            <dl class="detail-list">
              <div>
                <dt>Profile</dt>
                <dd>{lastLaunch.profile}</dd>
              </div>
              <div>
                <dt>Finished</dt>
                <dd>{lastLaunch.finished_at ?? 'not finished'}</dd>
              </div>
              <div>
                <dt>Exit</dt>
                <dd>
                  {lastLaunch.exit_code !== null ? `code ${lastLaunch.exit_code}` : 'no exit code'}
                  {#if lastLaunch.signal !== null}
                    <span class="muted"> / signal {lastLaunch.signal}</span>
                  {/if}
                </dd>
              </div>
            </dl>
            {#if lastLaunch.error_summary}
              <p class="inline-error" role="alert">{lastLaunch.error_summary}</p>
            {/if}
          </div>
        {:else}
          <p class="muted" data-testid="last-launch-none">No launches recorded yet.</p>
        {/if}
        <p class="muted small">Launch history count: {status.launch.history_count}</p>
      </section>
    </div>
  {/if}
</section>
