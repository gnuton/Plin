<script lang="ts">
  import { errorMessage, exportDiagnostics } from '../lib/api';
  import { copyTextToClipboard } from '../lib/clipboard';
  import { formatBytes } from '../lib/safeUrl';
  import type { DiagnosticsExport, DiagnosticsSummary } from '../lib/types';

  interface Props {
    summary: DiagnosticsSummary | null;
    loading: boolean;
    error: string | null;
    onRefresh: () => void | Promise<void>;
    onExported: (result: DiagnosticsExport) => void;
  }

  let { summary, loading, error, onRefresh, onExported }: Props = $props();

  let exporting = $state(false);
  let exportError = $state<string | null>(null);
  let exportResult = $state<DiagnosticsExport | null>(null);
  let copyMessage = $state<string | null>(null);

  async function handleExport(): Promise<void> {
    if (exporting) {
      return;
    }
    exporting = true;
    exportError = null;
    exportResult = null;
    copyMessage = null;
    try {
      const result = await exportDiagnostics();
      exportResult = result;
      onExported(result);
    } catch (err) {
      exportError = errorMessage(err);
    } finally {
      exporting = false;
    }
  }

  async function handleCopy(path: string): Promise<void> {
    const copied = await copyTextToClipboard(path);
    copyMessage = copied
      ? 'Archive path copied to clipboard.'
      : 'Copy failed. Select the path text and copy it manually.';
  }
</script>

<section class="view" aria-labelledby="diagnostics-title">
  <div class="view-header">
    <div>
      <p class="eyebrow">Local redacted support bundle</p>
      <h2 id="diagnostics-title">Diagnostics</h2>
    </div>
    <button
      type="button"
      class="button button--secondary"
      data-gamepad-focusable
      disabled={loading}
      onclick={() => void onRefresh()}
    >
      {loading ? 'Refreshing…' : 'Refresh diagnostics'}
    </button>
  </div>

  {#if error}
    <div class="banner banner--error" role="alert">
      <p><strong>Could not load diagnostics summary.</strong> {error}</p>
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

  {#if !summary && loading}
    <div class="panel loading-panel" role="status" aria-live="polite">
      <span class="spinner" aria-hidden="true"></span>
      Loading diagnostics summary…
    </div>
  {:else if !summary}
    <div class="panel empty-panel">
      <h3>No diagnostics summary yet</h3>
      <p>Refresh once the daemon is reachable.</p>
    </div>
  {:else}
    <div class="dashboard-grid">
      <section class="panel" aria-labelledby="diagnostics-summary-heading">
        <h3 id="diagnostics-summary-heading">Summary</h3>
        <dl class="detail-list">
          <div>
            <dt>Plin version</dt>
            <dd>{summary.plin_version}</dd>
          </div>
          <div>
            <dt>Config</dt>
            <dd>
              {summary.config_path ?? 'not configured'}
              <span class="badge" class:badge--ok={summary.config_valid} class:badge--error={!summary.config_valid}>
                {summary.config_valid ? 'valid' : 'invalid'}
              </span>
            </dd>
          </div>
          {#if summary.config_error}
            <div>
              <dt>Config error</dt>
              <dd class="inline-error">{summary.config_error}</dd>
            </div>
          {/if}
          <div>
            <dt>Data directory</dt>
            <dd><code class="path-text">{summary.data_dir}</code></dd>
          </div>
          <div>
            <dt>Exports directory</dt>
            <dd><code class="path-text">{summary.exports_dir}</code></dd>
          </div>
          <div>
            <dt>Existing exports</dt>
            <dd>{summary.exports_count}</dd>
          </div>
          {#if summary.latest_export}
            <div>
              <dt>Latest export</dt>
              <dd><code class="path-text">{summary.latest_export}</code></dd>
            </div>
          {/if}
          <div>
            <dt>Feed</dt>
            <dd>
              {summary.feed_enabled ? 'enabled' : 'disabled'} · {summary.feed_installed_count}
              installed
            </dd>
          </div>
          <div>
            <dt>Launch history</dt>
            <dd>{summary.launch_history_count} record{summary.launch_history_count === 1 ? '' : 's'}</dd>
          </div>
          <div>
            <dt>Redaction</dt>
            <dd>
              {#if summary.redaction}
                <span class="badge badge--ok">enabled</span>
              {:else}
                <span class="badge badge--error">off</span>
              {/if}
            </dd>
          </div>
        </dl>
      </section>

      <section class="panel" aria-labelledby="logs-heading">
        <h3 id="logs-heading">Logs</h3>
        {#if summary.logs.length === 0}
          <p class="muted" data-testid="logs-empty">No log files recorded yet.</p>
        {:else}
          <ul class="log-list">
            {#each summary.logs as log (log.name)}
              <li>
                <span><code>{log.name}</code></span>
                <span class="muted">{formatBytes(log.size_bytes)}</span>
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      <section class="panel diagnostics-export-panel" aria-labelledby="export-heading">
        <h3 id="export-heading">Export diagnostics</h3>
        <p>
          Export diagnostics creates a local archive containing versions, hardware/display
          summary, effective configuration, and recent logs. User paths, tokens, and serial
          numbers are redacted, and the archive is written locally under the exports directory.
          Nothing is uploaded and no network request is made.
        </p>

        {#if exportError}
          <div class="banner banner--error" role="alert" data-testid="export-error">
            <p><strong>Export failed.</strong> {exportError}</p>
          </div>
        {/if}

        <button
          type="button"
          class="button button--primary"
          data-gamepad-focusable
          disabled={exporting}
          onclick={() => void handleExport()}
        >
          {exporting ? 'Exporting…' : 'Export diagnostics archive'}
        </button>

        {#if exportResult}
          <div class="export-result" role="status" data-testid="export-result">
            <h4>Archive created</h4>
            <dl class="detail-list detail-list--compact">
              <div>
                <dt>Path</dt>
                <dd>
                  <code class="path-text" data-testid="export-path">{exportResult.path}</code>
                  <button
                    type="button"
                    class="button button--secondary button--small"
                    data-gamepad-focusable
                    onclick={() => { if (exportResult) { void handleCopy(exportResult.path); } }}
                  >
                    Copy path
                  </button>
                </dd>
              </div>
              <div>
                <dt>Size</dt>
                <dd>{formatBytes(exportResult.size_bytes)}</dd>
              </div>
              <div>
                <dt>SHA-256</dt>
                <dd><code class="hash-text">{exportResult.sha256}</code></dd>
              </div>
              <div>
                <dt>Created</dt>
                <dd>{exportResult.created_at}</dd>
              </div>
              <div>
                <dt>Contents</dt>
                <dd>
                  <ul class="archive-entries">
                    {#each exportResult.entries as entry (entry)}
                      <li><code>{entry}</code></li>
                    {/each}
                  </ul>
                </dd>
              </div>
            </dl>
            {#if copyMessage}
              <p class="muted small" role="status" aria-live="polite" data-testid="copy-status">
                {copyMessage}
              </p>
            {/if}
          </div>
        {/if}
      </section>
    </div>
  {/if}
</section>
