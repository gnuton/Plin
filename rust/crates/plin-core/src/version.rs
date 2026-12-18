/// Product version inherited from the Cargo workspace package metadata.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Returns the Plin version.
pub const fn version() -> &'static str {
    VERSION
}

/// Returns a stable product-and-version string for CLI and diagnostics output.
pub fn version_string() -> String {
    format!("plin {VERSION}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_workspace_version() {
        assert_eq!(VERSION, "0.1.0-alpha.1");
        assert_eq!(version(), VERSION);
        assert_eq!(version_string(), "plin 0.1.0-alpha.1");
    }
}
