<script lang="ts">
  import type { FeedResponse, StatusResponse } from '../lib/types';

  interface Props {
    status: StatusResponse | null;
    feed: FeedResponse | null;
    loading: boolean;
    onRefreshStatus: () => void | Promise<void>;
    onNavigate: (view: 'dashboard' | 'profiles' | 'feed' | 'diagnostics') => void;
  }

  let { status, feed, loading, onRefreshStatus, onNavigate }: Props = $props();

  const configReady = $derived(status?.config.valid === true);
  const profileCount = $derived(status?.profiles.length ?? 0);
  const feedEnabled = $derived(feed?.enabled === true);
</script>

<section class="view" aria-labelledby="setup-title">
  <div class="view-header">
    <div>
      <p class="eyebrow">Guided checklist</p>
      <h2 id="setup-title">Setup guide</h2>
    </div>
    <button
      type="button"
      class="button button--secondary"
      data-gamepad-focusable
      disabled={loading}
      onclick={() => void onRefreshStatus()}
    >
      {loading ? 'Checking…' : 'Refresh checks'}
    </button>
  </div>

  <p class="lede">
    This walking-skeleton checklist walks through the operations available today. Each action
    opens the real panel or refreshes live daemon state; nothing is simulated.
  </p>

  <ol class="setup-steps">
    <li class="panel setup-step">
      <div class="step-number" aria-hidden="true">1</div>
      <div class="step-body">
        <h3>Verify daemon &amp; configuration</h3>
        {#if status}
          <p>
            Daemon status:
            <span class="badge" class:badge--ok={status.status === 'ok'}>{status.status}</span>
            · Config:
            {#if configReady}
              <span class="badge badge--ok">valid</span>
            {:else}
              <span class="badge badge--error">needs attention</span>
            {/if}
          </p>
          <p class="muted">
            Config path: <code class="path-text">{status.config.path}</code>
          </p>
          {#if !configReady && status.config.error}
            <p class="inline-error" role="alert">{status.config.error.message}</p>
          {/if}
        {:else}
          <p class="muted">Status has not loaded yet. Refresh checks or open the dashboard.</p>
        {/if}
        <div class="button-row">
          <button
            type="button"
            class="button button--secondary"
            data-gamepad-focusable
            disabled={loading}
            onclick={() => void onRefreshStatus()}
          >
            Recheck status
          </button>
          <button
            type="button"
            class="button button--ghost"
            data-gamepad-focusable
            onclick={() => onNavigate('dashboard')}
          >
            Open Dashboard
          </button>
        </div>
      </div>
    </li>

    <li class="panel setup-step">
      <div class="step-number" aria-hidden="true">2</div>
      <div class="step-body">
        <h3>Review display profiles and roles</h3>
        <p>
          {#if profileCount > 0}
            {profileCount} profile{profileCount === 1 ? '' : 's'} configured
            {#if status?.default_profile}
              · default <span class="badge badge--accent">{status.default_profile}</span>
            {/if}
          {:else}
            No profiles are configured yet.
          {/if}
        </p>
        <p class="muted">
          Inspect connectors, EDID fingerprint matches, playfield/backglass/DMD/topper roles,
          display modes, rotation, scale, audio, and input summaries. This view is read-only in
          the walking skeleton.
        </p>
        <button
          type="button"
          class="button button--secondary"
          data-gamepad-focusable
          onclick={() => onNavigate('profiles')}
        >
          Review Displays
        </button>
      </div>
    </li>

    <li class="panel setup-step">
      <div class="step-number" aria-hidden="true">3</div>
      <div class="step-body">
        <h3>Optional Open Tables feed opt-in</h3>
        <p>
          Feed status:
          {#if feedEnabled}
            <span class="badge badge--ok">enabled</span>
            {feed?.automation_enabled ? '(automation opted in)' : '(automation off)'}
          {:else}
            <span class="badge">disabled by default</span>
          {/if}
        </p>
        <p class="muted">
          Off by default. Enabling requires explicitly accepting the curation and automation
          policy. No table is downloaded or installed on startup; installs happen only from
          explicit clicks on a validated manifest entry.
        </p>
        <button
          type="button"
          class="button button--secondary"
          data-gamepad-focusable
          onclick={() => onNavigate('feed')}
        >
          Open Open Tables
        </button>
      </div>
    </li>

    <li class="panel setup-step">
      <div class="step-number" aria-hidden="true">4</div>
      <div class="step-body">
        <h3>Export diagnostics</h3>
        <p class="muted">
          Create a local redacted archive containing versions, hardware/display summary, effective
          configuration, and recent logs. Paths, tokens, and serial numbers are redacted. The
          archive is never uploaded.
        </p>
        <button
          type="button"
          class="button button--secondary"
          data-gamepad-focusable
          onclick={() => onNavigate('diagnostics')}
        >
          Open Diagnostics
        </button>
      </div>
    </li>
  </ol>

  <div class="callout setup-hint">
    <p>
      <strong>Controller ready:</strong> use D-pad or left stick to move focus, A/Cross to select,
      and B/Circle to clear focus. Keyboard and mouse remain fully available.
    </p>
  </div>
</section>
