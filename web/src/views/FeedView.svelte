<script lang="ts">
  import {
    disableFeed,
    enableFeed,
    errorMessage,
    installFeed,
    validateFeed,
  } from '../lib/api';
  import ExternalLink from '../lib/ExternalLink.svelte';
  import { formatBytes, truncateMiddle } from '../lib/safeUrl';
  import type {
    FeedEntrySummary,
    FeedInstallResponse,
    FeedResponse,
    FeedValidateResponse,
  } from '../lib/types';

  interface Props {
    feed: FeedResponse | null;
    loading: boolean;
    error: string | null;
    onRefresh: () => Promise<void> | void;
    onFeedUpdated: (feed: FeedResponse) => void;
  }

  let { feed, loading, error, onRefresh, onFeedUpdated }: Props = $props();

  let policyAccepted = $state(false);
  let automation = $state(false);
  let enabling = $state(false);
  let disabling = $state(false);
  let actionError = $state<string | null>(null);
  let actionNotice = $state<string | null>(null);

  let manifestPath = $state('');
  let validating = $state(false);
  let validationError = $state<string | null>(null);
  let validation = $state<FeedValidateResponse | null>(null);

  let confirmingInstall = $state<FeedEntrySummary | null>(null);
  let installingId = $state<string | null>(null);
  let installError = $state<string | null>(null);
  let installResult = $state<FeedInstallResponse | null>(null);

  const isEnabled = $derived(feed?.enabled === true);

  async function handleEnable(): Promise<void> {
    if (!policyAccepted || enabling) {
      return;
    }
    enabling = true;
    actionError = null;
    actionNotice = null;
    try {
      const updated = await enableFeed(true, automation);
      onFeedUpdated(updated);
      actionNotice = updated.automation_enabled
        ? 'Open Tables enabled with automatic installs/updates opted in.'
        : 'Open Tables enabled with automation off (manual installs only).';
      policyAccepted = false;
      automation = false;
    } catch (err) {
      actionError = errorMessage(err);
    } finally {
      enabling = false;
    }
  }

  async function handleDisable(): Promise<void> {
    if (disabling) {
      return;
    }
    disabling = true;
    actionError = null;
    actionNotice = null;
    try {
      const updated = await disableFeed();
      onFeedUpdated(updated);
      actionNotice = 'Open Tables disabled. Installed entries and version cursors were kept.';
    } catch (err) {
      actionError = errorMessage(err);
    } finally {
      disabling = false;
    }
  }

  async function handleValidate(): Promise<void> {
    const path = manifestPath.trim();
    if (!path || validating) {
      if (!path) {
        validationError = 'Enter the path to a local signed manifest JSON file.';
      }
      return;
    }
    validating = true;
    validationError = null;
    validation = null;
    confirmingInstall = null;
    installError = null;
    installResult = null;
    try {
      validation = await validateFeed(path);
    } catch (err) {
      validationError = errorMessage(err);
    } finally {
      validating = false;
    }
  }

  function askInstall(entry: FeedEntrySummary): void {
    if (!isEnabled) {
      installError = 'Open Tables is disabled. Enable it explicitly before installing entries.';
      return;
    }
    installError = null;
    installResult = null;
    confirmingInstall = entry;
  }

  async function confirmInstall(entry: FeedEntrySummary): Promise<void> {
    if (!isEnabled) {
      installError = 'Open Tables is disabled. Enable it explicitly before installing entries.';
      return;
    }
    if (!validation || installingId !== null) {
      return;
    }
    installingId = entry.id;
    installError = null;
    installResult = null;
    try {
      const result = await installFeed(validation.manifest_path, entry.id);
      installResult = result;
      confirmingInstall = null;
      await onRefresh();
    } catch (err) {
      installError = errorMessage(err);
    } finally {
      installingId = null;
    }
  }
</script>

<section class="view" aria-labelledby="feed-title">
  <div class="view-header">
    <div>
      <p class="eyebrow">Opt-in curated content</p>
      <h2 id="feed-title">Open Tables feed</h2>
    </div>
    <button
      type="button"
      class="button button--secondary"
      data-gamepad-focusable
      disabled={loading}
      onclick={() => void onRefresh()}
    >
      {loading ? 'Refreshing…' : 'Refresh feed status'}
    </button>
  </div>

  {#if error}
    <div class="banner banner--error" role="alert">
      <p><strong>Could not load Open Tables status.</strong> {error}</p>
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

  {#if !feed && loading}
    <div class="panel loading-panel" role="status" aria-live="polite">
      <span class="spinner" aria-hidden="true"></span>
      Loading Open Tables status…
    </div>
  {:else if !feed}
    <div class="panel empty-panel">
      <h3>No feed status yet</h3>
      <p>Refresh once the daemon is reachable.</p>
    </div>
  {:else}
    <section class="panel" aria-labelledby="feed-optin-heading">
      <div class="section-heading-row">
        <h3 id="feed-optin-heading">Feed opt-in &amp; policy</h3>
        {#if feed.enabled}
          <span class="badge badge--ok">enabled</span>
        {:else}
          <span class="badge">disabled by default</span>
        {/if}
      </div>

      <p class="policy-copy">
        Open Tables is an opt-in, off-by-default curated channel for original or explicitly
        licensed ROM-free tables. Plin verifies a trusted Ed25519 signature and curation policy
        before any download: allowlisted SPDX license, license/evidence/source URLs, explicit
        redistribution and automation permission attestations, ROM-free status, no uncleared
        third-party assets, public HTTPS hosts, and payload hash/size checks. Community sites
        such as VPUniverse and VPForums are never scraped, proxied, or automated. Plin never
        writes <code>.info</code> files; VPinFE imports activated tables. No table is downloaded
        or installed on application start.
      </p>

      {#if actionError}
        <div class="banner banner--error" role="alert">
          <p>{actionError}</p>
        </div>
      {/if}
      {#if actionNotice}
        <div class="banner banner--success" role="status" aria-live="polite">
          <p>{actionNotice}</p>
        </div>
      {/if}

      {#if feed.enabled}
        <div class="feed-state-grid">
          <dl class="detail-list">
            <div>
              <dt>Feed state</dt>
              <dd><span class="badge badge--ok">enabled</span></dd>
            </div>
            <div>
              <dt>Automation</dt>
              <dd>
                {#if feed.automation_enabled}
                  <span class="badge badge--accent">opted in</span>
                {:else}
                  <span class="badge">off (manual installs only)</span>
                {/if}
              </dd>
            </div>
            <div>
              <dt>Policy accepted</dt>
              <dd>
                {feed.policy_accepted ? 'yes' : 'no'}
                {#if feed.accepted_policy_at}
                  <span class="muted">· {feed.accepted_policy_at}</span>
                {/if}
              </dd>
            </div>
            <div>
              <dt>Trusted keys</dt>
              <dd>
                {#each feed.trusted_keys as key (key.key_id)}
                  <span class="badge" class:badge--warning={key.test_only}>
                    {key.key_id}{key.test_only ? ' (test only)' : ''}
                  </span>
                {/each}
                <span class="muted">source: {feed.keys_source}</span>
              </dd>
            </div>
            <div>
              <dt>Data directory</dt>
              <dd><code class="path-text">{feed.data_dir}</code></dd>
            </div>
          </dl>
          <div class="button-row">
            <button
              type="button"
              class="button button--danger"
              data-gamepad-focusable
              disabled={disabling}
              onclick={() => void handleDisable()}
            >
              {disabling ? 'Disabling…' : 'Disable Open Tables'}
            </button>
          </div>
        </div>
        <p class="muted small">
          Automation is a separate opt-in. To change the automation setting, disable the feed and
          enable it again with the automation option explicitly checked.
        </p>
      {:else}
        <form
          class="enable-form"
          onsubmit={(event) => {
            event.preventDefault();
            void handleEnable();
          }}
        >
          <label class="checkbox-row" for="feed-policy-checkbox">
            <input
              id="feed-policy-checkbox"
              type="checkbox"
              data-gamepad-focusable
              bind:checked={policyAccepted}
              disabled={enabling}
            />
            <span>I have read and accept the Open Tables curation and automation policy.</span>
          </label>
          <label class="checkbox-row" for="feed-automation-checkbox">
            <input
              id="feed-automation-checkbox"
              type="checkbox"
              data-gamepad-focusable
              bind:checked={automation}
              disabled={enabling || !policyAccepted}
            />
            <span>
              Separately opt in to automatic installation and updates (only signed entries that
              declare automation permission; leave unchecked for manual installs only).
            </span>
          </label>
          <button
            type="submit"
            class="button button--primary"
            data-gamepad-focusable
            disabled={!policyAccepted || enabling}
          >
            {enabling ? 'Enabling…' : 'Enable Open Tables'}
          </button>
        </form>
      {/if}
    </section>

    <section class="panel" aria-labelledby="installed-heading">
      <div class="section-heading-row">
        <h3 id="installed-heading">Installed entries</h3>
        <span class="badge">{feed.installed_count} installed</span>
      </div>
      {#if feed.installed.length === 0}
        <p class="muted" data-testid="installed-empty">No Open Tables entries are installed.</p>
      {:else}
        <div class="entry-list">
          {#each feed.installed as entry (entry.entry_id)}
            <article class="entry-card" aria-label={`Installed ${entry.title}`}>
              <header class="entry-header">
                <div>
                  <h4>{entry.title}</h4>
                  <p class="muted small">
                    <code>{entry.entry_id}</code> · version {entry.version}
                  </p>
                </div>
                <span class="badge badge--ok">installed</span>
              </header>
              <dl class="detail-list detail-list--compact">
                <div>
                  <dt>License</dt>
                  <dd>{entry.license}</dd>
                </div>
                <div>
                  <dt>Attribution</dt>
                  <dd>{entry.attribution}</dd>
                </div>
                {#if entry.authors && entry.authors.length > 0}
                  <div>
                    <dt>Authors</dt>
                    <dd>{entry.authors.join(', ')}</dd>
                  </div>
                {/if}
                <div>
                  <dt>Feed source</dt>
                  <dd>{entry.feed_id} · feed version {entry.feed_version}</dd>
                </div>
                <div>
                  <dt>Installed at</dt>
                  <dd>{entry.installed_at}</dd>
                </div>
                <div>
                  <dt>Size / SHA-256</dt>
                  <dd>
                    {formatBytes(entry.size_bytes)}
                    <code class="hash-text">{truncateMiddle(entry.sha256, 28)}</code>
                  </dd>
                </div>
                {#if entry.provenance_path}
                  <div>
                    <dt>Provenance</dt>
                    <dd><code class="path-text">{entry.provenance_path}</code></dd>
                  </div>
                {/if}
              </dl>
              <div class="link-row">
                <ExternalLink url={entry.license_url} label="License text" />
                <ExternalLink url={entry.evidence_url} label="Redistribution evidence" />
                <ExternalLink url={entry.source_url} label="Source" />
                <ExternalLink url={entry.download_url} label="Download origin" />
              </div>
              {#if entry.files && entry.files.length > 0}
                <ul class="file-list">
                  {#each entry.files as file (file.filename)}
                    <li>
                      <code>{file.filename}</code> ({file.role}, {formatBytes(file.size_bytes)})
                    </li>
                  {/each}
                </ul>
              {/if}
            </article>
          {/each}
        </div>
      {/if}
    </section>

    <section class="panel" aria-labelledby="validate-heading">
      <h3 id="validate-heading">Validate a manifest</h3>
      <p class="muted">
        Validation reads a local signed manifest file and verifies its signature and curation
        policy. It does not download or install anything. Installs are only available after the
        feed is explicitly enabled.
      </p>
      <form
        class="validate-form"
        onsubmit={(event) => {
          event.preventDefault();
          void handleValidate();
        }}
      >
        <label for="manifest-path-input">Manifest path</label>
        <div class="input-row">
          <input
            id="manifest-path-input"
            type="text"
            autocomplete="off"
            spellcheck="false"
            placeholder="/path/to/feed.json"
            bind:value={manifestPath}
            data-gamepad-focusable
            disabled={validating}
          />
          <button
            type="submit"
            class="button button--secondary"
            data-gamepad-focusable
            disabled={validating || manifestPath.trim().length === 0}
          >
            {validating ? 'Validating…' : 'Validate manifest'}
          </button>
        </div>
      </form>

      {#if validationError}
        <div class="banner banner--error" role="alert" data-testid="validation-error">
          <p><strong>Validation failed.</strong> {validationError}</p>
        </div>
      {/if}

      {#if validation}
        <div class="validation-summary" data-testid="validation-summary">
          <div class="section-heading-row">
            <h4>Manifest valid</h4>
            <span class="badge badge--ok">signature verified</span>
          </div>
          <dl class="detail-list detail-list--compact">
            <div>
              <dt>Manifest</dt>
              <dd><code class="path-text">{validation.manifest_path}</code></dd>
            </div>
            <div>
              <dt>Feed</dt>
              <dd>{validation.feed_id} · version {validation.feed_version}</dd>
            </div>
            <div>
              <dt>Generated</dt>
              <dd>{validation.generated_at}</dd>
            </div>
            <div>
              <dt>Manifest SHA-256</dt>
              <dd><code class="hash-text">{truncateMiddle(validation.manifest_sha256, 32)}</code></dd>
            </div>
            <div>
              <dt>Signatures</dt>
              <dd>
                {#each validation.signatures as signature (signature.key_id)}
                  <span class="badge">{signature.key_id} · {signature.algorithm}</span>
                {/each}
              </dd>
            </div>
            <div>
              <dt>Entries</dt>
              <dd>{validation.entries}</dd>
            </div>
          </dl>
          {#if !isEnabled}
            <p class="muted">
              Open Tables is disabled. Install buttons stay disabled until you enable the feed
              above.
            </p>
          {/if}

          {#if installError}
            <div class="banner banner--error" role="alert" data-testid="install-error">
              <p><strong>Install failed.</strong> {installError}</p>
            </div>
          {/if}

          {#if installResult}
            <div class="banner banner--success" role="status" data-testid="install-result">
              <h5>Installed {installResult.entry_id}</h5>
              <dl class="detail-list detail-list--compact">
                <div>
                  <dt>Version</dt>
                  <dd>{installResult.version}</dd>
                </div>
                <div>
                  <dt>License</dt>
                  <dd>{installResult.license}</dd>
                </div>
                <div>
                  <dt>Attribution</dt>
                  <dd>{installResult.attribution}</dd>
                </div>
                <div>
                  <dt>Path</dt>
                  <dd><code class="path-text">{installResult.path}</code></dd>
                </div>
                <div>
                  <dt>Provenance</dt>
                  <dd><code class="path-text">{installResult.provenance_path}</code></dd>
                </div>
                <div>
                  <dt>Size / SHA-256</dt>
                  <dd>
                    {formatBytes(installResult.size_bytes)}
                    <code class="hash-text">{truncateMiddle(installResult.sha256, 28)}</code>
                  </dd>
                </div>
              </dl>
              <p class="small muted">
                Plin activated the files atomically and wrote provenance. It does not write
                <code>.info</code>; VPinFE imports activated tables.
              </p>
            </div>
          {/if}

          {#if validation.entry_summaries.length === 0}
            <p class="muted" data-testid="manifest-empty">This manifest contains no entries.</p>
          {:else}
            <div class="entry-list">
              {#each validation.entry_summaries as entry, index (entry.id + '-' + index)}
                <article class="entry-card" data-testid="manifest-entry" aria-label={`Manifest entry ${entry.title}`}>
                  <header class="entry-header">
                    <div>
                      <h4>{entry.title}</h4>
                      <p class="muted small">
                        <code>{entry.id}</code> · version {entry.version}
                      </p>
                    </div>
                    <div class="badge-row">
                      {#if entry.installed}
                        <span class="badge badge--ok">installed {entry.installed_version ?? ''}</span>
                      {:else}
                        <span class="badge">not installed</span>
                      {/if}
                    </div>
                  </header>
                  <dl class="detail-list detail-list--compact">
                    <div>
                      <dt>Authors</dt>
                      <dd>{entry.authors.join(', ') || 'not specified'}</dd>
                    </div>
                    <div>
                      <dt>License</dt>
                      <dd>{entry.license}</dd>
                    </div>
                    <div>
                      <dt>Attribution</dt>
                      <dd>{entry.attribution}</dd>
                    </div>
                    <div>
                      <dt>Size</dt>
                      <dd>{formatBytes(entry.size_bytes)}</dd>
                    </div>
                    <div>
                      <dt>SHA-256</dt>
                      <dd><code class="hash-text">{truncateMiddle(entry.sha256, 32)}</code></dd>
                    </div>
                    <div>
                      <dt>Compatibility</dt>
                      <dd>
                        {entry.compatibility.runtime} · min {entry.compatibility.min_runtime_version}
                        {#if entry.compatibility.required_plugins.length > 0}
                          · plugins: {entry.compatibility.required_plugins.join(', ')}
                        {:else}
                          · no extra plugins
                        {/if}
                      </dd>
                    </div>
                  </dl>
                  <ul class="policy-flags" aria-label="Entry policy attestations">
                    <li>
                      <span class="badge" class:badge--ok={entry.rom_free} class:badge--error={!entry.rom_free}>
                        ROM-free: {entry.rom_free ? 'yes' : 'no'}
                      </span>
                    </li>
                    <li>
                      <span class="badge" class:badge--ok={entry.redistribution_allowed} class:badge--error={!entry.redistribution_allowed}>
                        Redistribution: {entry.redistribution_allowed ? 'allowed' : 'not allowed'}
                      </span>
                    </li>
                    <li>
                      <span class="badge" class:badge--ok={entry.automation_allowed}>
                        Automation: {entry.automation_allowed ? 'allowed' : 'not allowed'}
                      </span>
                    </li>
                    <li>
                      <span class="badge" class:badge--ok={entry.third_party_assets_cleared}>
                        Assets cleared: {entry.third_party_assets_cleared ? 'yes' : 'no'}
                      </span>
                    </li>
                  </ul>
                  <div class="link-row">
                    <ExternalLink url={entry.license_url} label="License text" />
                    <ExternalLink url={entry.evidence_url} label="Redistribution evidence" />
                    <ExternalLink url={entry.source_url} label="Source" />
                    <ExternalLink url={entry.download_url} label="Download URL" />
                  </div>
                  <div class="entry-actions">
                    {#if confirmingInstall?.id === entry.id}
                      <div class="confirm-box" role="group" aria-label={`Confirm install ${entry.title}`}>
                        <p>
                          Install <strong>{entry.title}</strong> version {entry.version} from
                          <code class="path-text">{validation.manifest_path}</code>? Plin will
                          download from the signed public HTTPS URL, verify the payload hash and
                          size, and stage/activate files with provenance. Manual install sends
                          <code>auto: false</code>.
                        </p>
                        <div class="button-row">
                          <button
                            type="button"
                            class="button button--primary"
                            data-gamepad-focusable
                            disabled={!isEnabled || installingId !== null}
                            onclick={() => void confirmInstall(entry)}
                          >
                            {installingId === entry.id ? 'Installing…' : 'Confirm install'}
                          </button>
                          <button
                            type="button"
                            class="button button--ghost"
                            data-gamepad-focusable
                            disabled={installingId !== null}
                            onclick={() => {
                              confirmingInstall = null;
                            }}
                          >
                            Cancel
                          </button>
                        </div>
                      </div>
                    {:else}
                      <button
                        type="button"
                        class="button button--secondary"
                        data-gamepad-focusable
                        disabled={!isEnabled || installingId !== null}
                        onclick={() => askInstall(entry)}
                      >
                        {entry.installed ? `Install ${entry.id} again` : `Install ${entry.id}`}
                      </button>
                    {/if}
                  </div>
                </article>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </section>
  {/if}
</section>
