use crate::error::VpxError;

/// Capability manifest for a VPX runtime adapter.
///
/// The fields describe engine/plugin features, not whether the current table
/// wants them: table compatibility flags then disable individual plugins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VpxCapabilities {
    pub b2s: bool,
    pub pup: bool,
    pub dof: bool,
    pub dmdutil: bool,
    pub altsound: bool,
    pub scoreview: bool,
    pub topper: bool,
}

impl VpxCapabilities {
    /// Capabilities of the pinned VPX 10.9 BGFX runtime line.
    pub const fn vpx109() -> Self {
        Self {
            b2s: true,
            pup: true,
            dof: true,
            dmdutil: true,
            altsound: true,
            scoreview: true,
            topper: true,
        }
    }
}

/// Versioned adapter for VPX configuration, launch argv, and capabilities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VpxAdapter {
    id: &'static str,
    capabilities: VpxCapabilities,
}

/// Stable identifier of the supported R1 adapter.
pub const SUPPORTED_ADAPTER: &str = "vpx109";

impl VpxAdapter {
    /// Selects an adapter by configuration id.
    ///
    /// Only `"vpx109"` is accepted in R1. Unknown adapters produce an
    /// actionable error naming the supported adapter.
    pub fn select(adapter: &str) -> Result<Self, VpxError> {
        if adapter == SUPPORTED_ADAPTER {
            Ok(Self::vpx109())
        } else {
            Err(VpxError::UnknownAdapter {
                adapter: adapter.to_string(),
                supported: SUPPORTED_ADAPTER,
            })
        }
    }

    /// Returns the VPX 10.9 adapter with its compile-time capability manifest.
    pub const fn vpx109() -> Self {
        Self {
            id: SUPPORTED_ADAPTER,
            capabilities: VpxCapabilities::vpx109(),
        }
    }

    pub const fn id(&self) -> &'static str {
        self.id
    }

    pub const fn capabilities(&self) -> VpxCapabilities {
        self.capabilities
    }
}

/// Convenience wrapper around [`VpxAdapter::select`].
pub fn select_adapter(adapter: &str) -> Result<VpxAdapter, VpxError> {
    VpxAdapter::select(adapter)
}
