<script lang="ts">
  import { onMount } from 'svelte';
  import {
    errorMessage,
    getDiagnostics,
    getFeed,
    getProfiles,
    getStatus,
  } from './lib/api';
  import {
    describeGamepadStatus,
    createGamepadNavigator,
    type GamepadStatus,
  } from './lib/gamepad';
  import { hasSessionToken } from './lib/session';
  import type {
    DiagnosticsExport,
    DiagnosticsSummary,
    FeedResponse,
    ProfilesResponse,
    StatusResponse,
  } from './lib/types';
  import Dashboard from './views/Dashboard.svelte';
  import SetupGuide from './views/SetupGuide.svelte';
  import ProfilesView from './views/ProfilesView.svelte';
  import FeedView from './views/FeedView.svelte';
  import DiagnosticsView from './views/DiagnosticsView.svelte';

  type ViewId = 'dashboard' | 'setup' | 'profiles' | 'feed' | 'diagnostics';

  const views: { id: ViewId; label: string }[] = [
    { id: 'dashboard', label: 'Dashboard' },
    { id: 'setup', label: 'Setup Guide' },
    { id: 'profiles', label: 'Displays' },
    { id: 'feed', label: 'Open Tables' },
    { id: 'diagnostics', label: 'Diagnostics' },
  ];

  let activeView = $state<ViewId>('dashboard');
  let servedByPlind = $state(hasSessionToken());

  let status = $state<StatusResponse | null>(null);
  let statusError = $state<string | null>(null);
  let statusLoading = $state(false);

  let profiles = $state<ProfilesResponse | null>(null);
  let profilesError = $state<string | null>(null);
  let profilesLoading = $state(false);

  let feed = $state<FeedResponse | null>(null);
  let feedError = $state<string | null>(null);
  let feedLoading = $state(false);

  let diagnostics = $state<DiagnosticsSummary | null>(null);
  let diagnosticsError = $state<string | null>(null);
  let diagnosticsLoading = $state(false);

  let gamepadStatus = $state<GamepadStatus>({
    available: false,
    connected: false,
    connectedCount: 0,
  });

  const daemonLabel = $derived(
    status
      ? status.status === 'ok'
        ? 'Daemon online'
        : `Daemon ${status.status}`
      : statusError
        ? 'Daemon unreachable'
        : statusLoading
          ? 'Connecting…'
          : 'Daemon status unknown',
  );
  const daemonTone = $derived(
    status?.status === 'ok' ? 'ok' : statusError ? 'error' : 'pending',
  );

  async function loadStatus(): Promise<void> {
    statusLoading = true;
    statusError = null;
    try {
      status = await getStatus();
    } catch (error) {
      statusError = errorMessage(error);
    } finally {
      statusLoading = false;
    }
  }

  async function loadProfiles(): Promise<void> {
    profilesLoading = true;
    profilesError = null;
    try {
      profiles = await getProfiles();
    } catch (error) {
      profilesError = errorMessage(error);
    } finally {
      profilesLoading = false;
    }
  }

  async function loadFeed(): Promise<void> {
    feedLoading = true;
    feedError = null;
    try {
      feed = await getFeed();
    } catch (error) {
      feedError = errorMessage(error);
    } finally {
      feedLoading = false;
    }
  }

  async function loadDiagnostics(): Promise<void> {
    diagnosticsLoading = true;
    diagnosticsError = null;
    try {
      diagnostics = await getDiagnostics();
    } catch (error) {
      diagnosticsError = errorMessage(error);
    } finally {
      diagnosticsLoading = false;
    }
  }

  async function loadAll(): Promise<void> {
    await Promise.all([loadStatus(), loadProfiles(), loadFeed(), loadDiagnostics()]);
  }

  async function refreshSetup(): Promise<void> {
    await Promise.all([loadStatus(), loadFeed()]);
  }

  function navigate(view: ViewId): void {
    activeView = view;
  }

  function handleFeedUpdated(next: FeedResponse): void {
    feed = next;
    feedError = null;
  }

  function handleDiagnosticsExported(result: DiagnosticsExport): void {
    if (diagnostics) {
      diagnostics = {
        ...diagnostics,
        exports_count: diagnostics.exports_count + 1,
        latest_export: result.path,
      };
    }
  }

  onMount(() => {
    const gamepadNavigator = createGamepadNavigator({
      onStatus: (nextStatus) => {
        gamepadStatus = nextStatus;
      },
      onBack: () => {
        const active = document.activeElement as HTMLElement | null;
        if (active && active !== document.body) {
          active.blur();
        }
      },
    });
    gamepadNavigator.start();

    if (servedByPlind) {
      void loadAll();
    }

    return () => {
      gamepadNavigator.stop();
    };
  });
</script>

<div class="app-shell">
  <header class="app-header">
    <div class="brand">
      <img class="brand-mark" src="/favicon.svg" alt="" width="44" height="44" />
      <div>
        <h1 class="brand-title">Plin</h1>
        <p class="brand-subtitle">Setup &amp; Control · walking skeleton</p>
      </div>
    </div>
    {#if servedByPlind}
      <div class="header-status">
        <span class="status-pill status-pill--{daemonTone}" data-testid="daemon-status-pill">
          <span class="status-dot" aria-hidden="true"></span>
          {daemonLabel}
        </span>
        <p class="controller-hint" data-testid="gamepad-status">
          {describeGamepadStatus(gamepadStatus)}
        </p>
      </div>
    {/if}
  </header>

  {#if !servedByPlind}
    <main id="main" class="main-content">
      <section class="panel no-session-panel" aria-labelledby="no-session-title">
        <p class="eyebrow">Session bootstrap</p>
        <h2 id="no-session-title">Not served by plind</h2>
        <p>
          This page opened without a per-session plind token. The control UI must be served
          same-origin by the daemon so it can inject a short-lived session credential into the page.
        </p>
        <div class="callout">
          <p>
            Start the daemon with the built UI directory, then open the loopback URL it prints:
          </p>
          <pre class="code-block">plind --web-dir web/dist</pre>
          <p class="muted">
            Vite dev mode (<code>pnpm --dir web dev</code>) does not provide a token and does not
            fabricate one. Build with <code>pnpm --dir web build</code> and serve through plind.
          </p>
        </div>
      </section>
    </main>
  {:else}
    <nav class="tab-nav" aria-label="Plin setup sections">
      {#each views as view (view.id)}
        <button
          type="button"
          class="tab-button"
          class:active={activeView === view.id}
          aria-current={activeView === view.id ? 'page' : undefined}
          data-gamepad-focusable
          onclick={() => navigate(view.id)}
        >
          {view.label}
        </button>
      {/each}
    </nav>

    <main id="main" class="main-content">
      {#if activeView === 'dashboard'}
        <Dashboard
          {status}
          loading={statusLoading}
          error={statusError}
          onRefresh={loadStatus}
          onNavigate={navigate}
        />
      {:else if activeView === 'setup'}
        <SetupGuide
          {status}
          {feed}
          loading={statusLoading || feedLoading}
          onRefreshStatus={refreshSetup}
          onNavigate={navigate}
        />
      {:else if activeView === 'profiles'}
        <ProfilesView
          response={profiles}
          loading={profilesLoading}
          error={profilesError}
          onRefresh={loadProfiles}
        />
      {:else if activeView === 'feed'}
        <FeedView
          {feed}
          loading={feedLoading}
          error={feedError}
          onRefresh={loadFeed}
          onFeedUpdated={handleFeedUpdated}
        />
      {:else if activeView === 'diagnostics'}
        <DiagnosticsView
          summary={diagnostics}
          loading={diagnosticsLoading}
          error={diagnosticsError}
          onRefresh={loadDiagnostics}
          onExported={handleDiagnosticsExported}
        />
      {/if}
    </main>
  {/if}

  <footer class="app-footer">
    <p>
      Plin is a working codename. Local-first control daemon; no telemetry, no external CDNs,
      and no automatic table installs.
    </p>
  </footer>
</div>
