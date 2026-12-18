<script lang="ts">
  import type { ProfileDisplay, ProfilesResponse } from '../lib/types';
  import { truncateMiddle } from '../lib/safeUrl';

  interface Props {
    response: ProfilesResponse | null;
    loading: boolean;
    error: string | null;
    onRefresh: () => void | Promise<void>;
  }

  let { response, loading, error, onRefresh }: Props = $props();

  const standardRoles = ['playfield', 'backglass', 'dmd', 'topper'] as const;

  function roleClass(role: string): string {
    const normalized = role.toLowerCase();
    if ((standardRoles as readonly string[]).includes(normalized)) {
      return `role-${normalized}`;
    }
    return 'role-other';
  }

  function rolePresent(displayList: ProfileDisplay[], role: string): boolean {
    return displayList.some((display) => display.role === role);
  }

  function modeText(display: ProfileDisplay): string {
    const mode = display.mode;
    if (!mode || (mode.width === 0 && mode.height === 0)) {
      return 'mode not set';
    }
    const refresh = mode.refresh > 0 ? ` @ ${mode.refresh} Hz` : '';
    const depth = mode.depth > 0 ? ` · ${mode.depth}-bit` : '';
    return `${mode.width}×${mode.height}${refresh}${depth}`;
  }
</script>

<section class="view" aria-labelledby="profiles-title">
  <div class="view-header">
    <div>
      <p class="eyebrow">Read-only configuration summary</p>
      <h2 id="profiles-title">Displays &amp; profiles</h2>
    </div>
    <button
      type="button"
      class="button button--secondary"
      data-gamepad-focusable
      disabled={loading}
      onclick={() => void onRefresh()}
    >
      {loading ? 'Refreshing…' : 'Refresh profiles'}
    </button>
  </div>

  {#if error}
    <div class="banner banner--error" role="alert">
      <p><strong>Could not load profiles.</strong> {error}</p>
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

  {#if !response && loading}
    <div class="panel loading-panel" role="status" aria-live="polite">
      <span class="spinner" aria-hidden="true"></span>
      Loading display profiles…
    </div>
  {:else if !response}
    <div class="panel empty-panel">
      <h3>No profile data yet</h3>
      <p>Refresh profiles once the daemon is reachable.</p>
    </div>
  {:else}
    {#if !response.valid}
      <div class="banner banner--warning" role="alert">
        <p>
          <strong>Configuration is not valid.</strong>
          {response.config.error?.message ?? 'Fix config.toml and refresh.'}
        </p>
      </div>
    {/if}

    {#if response.profiles.length === 0}
      <div class="panel empty-panel">
        <h3>No display profiles configured</h3>
        <p>
          Add a profile to <code class="path-text">{response.config_path}</code> to describe
          displays, roles, audio, and input mappings.
        </p>
      </div>
    {:else}
      <div class="profile-list">
        {#each response.profiles as profile (profile.name)}
          <article class="panel profile-card" aria-labelledby={`profile-${profile.name}`}>
            <header class="profile-header">
              <div>
                <h3 id={`profile-${profile.name}`}>{profile.name}</h3>
                <p class="muted small">
                  {profile.display_count} display{profile.display_count === 1 ? '' : 's'} ·
                  {profile.match_displays_count} EDID fingerprint{profile.match_displays_count === 1 ? '' : 's'}
                </p>
              </div>
              <div class="badge-row">
                {#if profile.default}
                  <span class="badge badge--accent">default</span>
                {/if}
                <span class="badge">{profile.table_override_count} table override{profile.table_override_count === 1 ? '' : 's'}</span>
              </div>
            </header>

            <div class="role-chip-row" aria-label="Role assignment overview">
              {#each standardRoles as role}
                <span
                  class="role-chip role-chip--{role}"
                  class:role-chip--present={rolePresent(profile.displays, role)}
                  class:role-chip--absent={!rolePresent(profile.displays, role)}
                >
                  <span class="role-chip-name">{role}</span>
                  <span class="role-chip-state">{rolePresent(profile.displays, role) ? 'assigned' : 'not assigned'}</span>
                </span>
              {/each}
            </div>

            <div class="profile-section">
              <h4>Display layout</h4>
              {#if profile.displays.length === 0}
                <p class="muted">No displays assigned in this profile.</p>
              {:else}
                <div class="display-grid">
                  {#each profile.displays as display, index (display.id || `${display.role}-${index}`)}
                    <section class="display-card {roleClass(display.role)}" aria-label={`${display.role} display`}>
                      <div class="display-card-head">
                        <span class="role-chip role-chip--{roleClass(display.role).replace('role-', '')} role-chip--present">
                          {display.role}
                        </span>
                        <span class="muted small">{display.fullscreen || 'mode not set'}</span>
                      </div>
                      <dl class="detail-list detail-list--compact">
                        <div>
                          <dt>Connector</dt>
                          <dd>{truncateMiddle(display.connector_hint ?? 'not specified', 24)}</dd>
                        </div>
                        <div>
                          <dt>EDID</dt>
                          <dd><code class="path-text">{truncateMiddle(display.id || 'not specified', 30)}</code></dd>
                        </div>
                        <div>
                          <dt>Mode</dt>
                          <dd>{modeText(display)}</dd>
                        </div>
                        {#if display.output_mode}
                          <div>
                            <dt>Output</dt>
                            <dd>{display.output_mode}</dd>
                          </div>
                        {/if}
                        {#if display.rect}
                          <div>
                            <dt>Rect</dt>
                            <dd>
                              x {display.rect.x}, y {display.rect.y} · {display.rect.width}×{display.rect.height}
                            </dd>
                          </div>
                        {/if}
                        <div>
                          <dt>Scale</dt>
                          <dd>{display.scale}×</dd>
                        </div>
                        <div>
                          <dt>Rotation</dt>
                          <dd>OS {display.os_rotation} · render {display.render_rotation}°</dd>
                        </div>
                      </dl>
                    </section>
                  {/each}
                </div>
              {/if}
            </div>

            <div class="profile-section">
              <h4>EDID fingerprints</h4>
              {#if profile.match_displays.length === 0}
                <p class="muted">No EDID fingerprints matched; this profile is manual fallback.</p>
              {:else}
                <ul class="fingerprint-list">
                  {#each profile.match_displays as fingerprint, index (fingerprint + index)}
                    <li>
                      <code class="path-text">{truncateMiddle(fingerprint, 30)}</code>
                      <span class="muted small">{fingerprint.length} chars</span>
                    </li>
                  {/each}
                </ul>
              {/if}
            </div>

            <div class="profile-summaries">
              <div class="summary-block">
                <h4>Audio</h4>
                <dl class="detail-list detail-list--compact">
                  <div>
                    <dt>Playfield sink</dt>
                    <dd>{profile.audio.playfield_sink || 'default output'}</dd>
                  </div>
                  <div>
                    <dt>Backglass sink</dt>
                    <dd>{profile.audio.backglass_sink || 'default output'}</dd>
                  </div>
                  <div>
                    <dt>Playfield mode</dt>
                    <dd>{profile.audio.playfield_mode}</dd>
                  </div>
                  <div>
                    <dt>Haptic sink</dt>
                    <dd>{profile.audio.haptic_sink || 'not set'}</dd>
                  </div>
                  <div>
                    <dt>Volume</dt>
                    <dd>
                      playfield {profile.audio.volume.playfield}% · backglass
                      {profile.audio.volume.backglass}% · haptic {profile.audio.volume.haptic}%
                    </dd>
                  </div>
                </dl>
              </div>
              <div class="summary-block">
                <h4>Input &amp; cabinet</h4>
                <dl class="detail-list detail-list--compact">
                  <div>
                    <dt>Controller profile</dt>
                    <dd>{profile.input.controller_profile}</dd>
                  </div>
                  <div>
                    <dt>Steam Input</dt>
                    <dd>{profile.input.use_steam_input ? 'enabled' : 'disabled'}</dd>
                  </div>
                  <div>
                    <dt>Nudge</dt>
                    <dd>
                      {#if profile.input.nudge}
                        {profile.input.nudge.sensor}
                        {#if profile.input.nudge.cabinet_weight_kg}
                          · {profile.input.nudge.cabinet_weight_kg} kg
                        {/if}
                      {:else}
                        not configured
                      {/if}
                    </dd>
                  </div>
                  <div>
                    <dt>DOF</dt>
                    <dd>
                      {profile.dof.enabled ? 'enabled' : 'disabled'} · safety all-off on exit
                      {profile.dof.safety_all_off_on_exit ? 'on' : 'off'}
                    </dd>
                  </div>
                </dl>
              </div>
            </div>
          </article>
        {/each}
      </div>
    {/if}
  {/if}
</section>
