// TypeScript mirrors of the JSON DTOs exposed by plind (/api/v1/*).
// Keep these in sync with rust/crates/plind/src/server.rs and the API tests.

export interface ApiErrorBody {
  error: {
    code: string;
    message: string;
  };
}

export interface ConfigErrorInfo {
  kind: string;
  message: string;
  missing: boolean;
}

export interface ConfigStatus {
  path: string;
  exists: boolean;
  valid: boolean;
  default_profile: string | null;
  error?: ConfigErrorInfo;
}

export interface DisplayMode {
  width: number;
  height: number;
  refresh: number;
  depth: number;
}

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface ProfileDisplay {
  id: string;
  connector_hint: string | null;
  role: string;
  mode: DisplayMode;
  fullscreen: string;
  output_mode: string | null;
  rect: Rect | null;
  scale: number;
  os_rotation: string;
  render_rotation: number;
}

export interface RoleSummary {
  role: string;
  connector_hint: string | null;
}

export interface VolumeSummary {
  playfield: number;
  backglass: number;
  haptic: number;
}

export interface AudioSummary {
  playfield_sink: string;
  backglass_sink: string;
  playfield_mode: string;
  haptic_sink: string;
  volume: VolumeSummary;
}

export interface NudgeSummary {
  sensor: string;
  cabinet_weight_kg?: number | null;
}

export interface InputSummary {
  controller_profile: string;
  use_steam_input: boolean;
  nudge: NudgeSummary | null;
}

export interface DofSummary {
  enabled: boolean;
  safety_all_off_on_exit: boolean;
}

export interface ProfileSummary {
  name: string;
  default: boolean;
  match_displays: string[];
  match_displays_count: number;
  displays: ProfileDisplay[];
  display_count: number;
  role_summary: RoleSummary[];
  audio: AudioSummary;
  input: InputSummary;
  dof: DofSummary;
  table_override_count: number;
}

export interface ProfilesResponse {
  schema: number;
  config_path: string;
  valid: boolean;
  config: ConfigStatus;
  default_profile: string | null;
  profiles: ProfileSummary[];
}

export interface SessionInfo {
  http_host: string;
  listen_addr: string;
  http_port: number;
  runtime_dir: string;
  unix_socket: string;
  state_file: string;
  started_at: string;
  transports: string[];
  auth: string;
  pid: number;
}

export interface RuntimeInfo {
  configured_id: string | null;
  active_id: string | null;
  installed: string[];
  installed_count: number;
  error: string | null;
}

export interface FeedCursor {
  feed_version: number;
  manifest_sha256: string;
  accepted_at: string;
}

export interface FeedErrorInfo {
  kind: string;
  message: string;
}

export interface FeedSummary {
  enabled: boolean;
  automation_enabled?: boolean;
  policy_accepted?: boolean;
  installed_count?: number;
  accepted_feed_versions?: Record<string, FeedCursor>;
  error?: FeedErrorInfo;
}

export interface LaunchSummary {
  launch_id: string;
  state: string;
  success: boolean;
  cancelled: boolean;
  timed_out: boolean;
  started_at: string;
  finished_at: string | null;
  table_id: string;
  table_path: string;
  profile: string;
  runtime_id: string;
  exit_code: number | null;
  signal: number | null;
  error_summary: string | null;
  report_path: string | null;
}

export interface LaunchInfo {
  active: LaunchSummary | null;
  last_report: LaunchSummary | null;
  history_count: number;
}

export interface WebUiInfo {
  enabled: boolean;
}

export interface StatusResponse {
  schema: number;
  status: string;
  version: string;
  pid: number;
  uptime_seconds: number;
  config: ConfigStatus;
  profiles: ProfileSummary[];
  default_profile: string | null;
  session: SessionInfo;
  runtime: RuntimeInfo;
  feed: FeedSummary;
  launch: LaunchInfo;
  web_ui?: WebUiInfo;
}

export interface TrustedKey {
  key_id: string;
  test_only: boolean;
}

export interface ProvenanceFile {
  filename: string;
  role: string;
  sha256: string;
  size_bytes: number;
}

export interface CompatibilityInfo {
  runtime: string;
  min_runtime_version: string;
  required_plugins: string[];
}

export interface FeedEntrySummary {
  id: string;
  title: string;
  authors: string[];
  license: string;
  license_url: string;
  evidence_url: string;
  source_url: string;
  download_url: string;
  sha256: string;
  size_bytes: number;
  version: string;
  rom_free: boolean;
  automation_allowed: boolean;
  redistribution_allowed: boolean;
  third_party_assets_cleared: boolean;
  attribution: string;
  compatibility: CompatibilityInfo;
  installed?: boolean;
  installed_version?: string | null;
}

export interface InstalledEntry {
  entry_id: string;
  title: string;
  feed_id: string;
  feed_version: number;
  manifest_sha256: string;
  version: string;
  filename: string;
  relative_path: string;
  sha256: string;
  size_bytes: number;
  installed_at: string;
  attribution: string;
  license: string;
  license_url?: string;
  evidence_url?: string;
  source_url?: string;
  download_url?: string;
  authors?: string[];
  rom_free?: boolean;
  automation_allowed?: boolean;
  redistribution_allowed?: boolean;
  third_party_assets_cleared?: boolean;
  compatibility?: CompatibilityInfo;
  files?: ProvenanceFile[];
  provenance_path?: string;
}

export interface FeedResponse {
  schema: number;
  data_dir: string;
  enabled: boolean;
  automation_enabled: boolean;
  policy_accepted: boolean;
  accepted_policy_at: string | null;
  accepted_feed_versions: Record<string, FeedCursor>;
  installed: InstalledEntry[];
  installed_count: number;
  trusted_keys: TrustedKey[];
  keys_source: string;
}

export interface FeedSignatureInfo {
  key_id: string;
  algorithm: string;
}

export interface FeedValidateResponse {
  valid: boolean;
  manifest_path: string;
  feed_id: string;
  feed_version: number;
  generated_at: string;
  entries: number;
  entry_summaries: FeedEntrySummary[];
  manifest_sha256: string;
  signatures: FeedSignatureInfo[];
}

export interface FeedInstallResponse {
  installed: boolean;
  entry_id: string;
  feed_id: string;
  feed_version: number;
  manifest_sha256: string;
  version: string;
  filename: string;
  path: string;
  provenance_path: string;
  installed_at: string;
  sha256: string;
  size_bytes: number;
  attribution: string;
  license: string;
}

export interface LogSummary {
  name: string;
  size_bytes: number;
}

export interface DiagnosticsSummary {
  schema: number;
  plin_version: string;
  config_path: string | null;
  config_exists: boolean;
  config_valid: boolean;
  config_error: string | null;
  data_dir: string;
  logs: LogSummary[];
  exports_dir: string;
  exports_count: number;
  latest_export: string | null;
  feed_enabled: boolean;
  feed_installed_count: number;
  launch_history_count: number;
  redaction: boolean;
}

export interface DiagnosticsExport {
  schema: number;
  path: string;
  sha256: string;
  size_bytes: number;
  created_at: string;
  entries: string[];
}
