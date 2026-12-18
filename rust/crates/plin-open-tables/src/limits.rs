/// Hard limits from the Open Tables feed contract (ADR §8.1).
pub const DEFAULT_MANIFEST_MAX_BYTES: u64 = 2 * 1024 * 1024;
pub const DEFAULT_MAX_ENTRIES: usize = 1000;
pub const MAX_TABLE_PAYLOAD_BYTES: u64 = 512 * 1024 * 1024;
pub const DEFAULT_SIDECAR_MAX_BYTES: u64 = 256 * 1024;
pub const DEFAULT_SIDECAR_TOTAL_MAX_BYTES: u64 = 1024 * 1024;
pub const DEFAULT_MAX_REDIRECTS: usize = 5;

/// Injectable feed limits. Defaults match the contract in
/// `docs/03-architecture-decision.md` §8.1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub manifest_max_bytes: u64,
    pub max_entries: usize,
    pub payload_max_bytes: u64,
    pub sidecar_max_bytes: u64,
    pub sidecar_total_max_bytes: u64,
    pub max_redirects: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            manifest_max_bytes: DEFAULT_MANIFEST_MAX_BYTES,
            max_entries: DEFAULT_MAX_ENTRIES,
            payload_max_bytes: MAX_TABLE_PAYLOAD_BYTES,
            sidecar_max_bytes: DEFAULT_SIDECAR_MAX_BYTES,
            sidecar_total_max_bytes: DEFAULT_SIDECAR_TOTAL_MAX_BYTES,
            max_redirects: DEFAULT_MAX_REDIRECTS,
        }
    }
}

impl Limits {
    /// Convenience constructor for tests that need small limits.
    pub fn with_max_entries(mut self, max_entries: usize) -> Self {
        self.max_entries = max_entries;
        self
    }

    pub fn with_manifest_max_bytes(mut self, manifest_max_bytes: u64) -> Self {
        self.manifest_max_bytes = manifest_max_bytes;
        self
    }

    pub fn with_payload_max_bytes(mut self, payload_max_bytes: u64) -> Self {
        self.payload_max_bytes = payload_max_bytes;
        self
    }

    pub fn with_max_redirects(mut self, max_redirects: usize) -> Self {
        self.max_redirects = max_redirects;
        self
    }
}
