use std::fmt;
use std::str::FromStr;

/// Numeric glibc `major.minor` version used for floor comparisons.
///
/// Ordering is numeric component-wise, so `2.9 < 2.35 < 2.36` (not lexical).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GlibcVersion {
    pub major: u32,
    pub minor: u32,
}

impl GlibcVersion {
    pub const fn new(major: u32, minor: u32) -> Self {
        Self { major, minor }
    }

    /// Parses strict `major.minor` with ASCII decimal digits and no extra
    /// components or whitespace.
    pub fn parse(value: &str) -> Result<Self, String> {
        let mut parts = value.split('.');
        let major = parts
            .next()
            .filter(|part| !part.is_empty())
            .ok_or_else(|| "expected `major.minor`".to_string())?;
        let minor = parts
            .next()
            .filter(|part| !part.is_empty())
            .ok_or_else(|| "expected `major.minor`".to_string())?;
        if parts.next().is_some() {
            return Err("expected exactly `major.minor`".to_string());
        }
        if !major.bytes().all(|byte| byte.is_ascii_digit())
            || !minor.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err("major and minor must be ASCII decimal numbers".to_string());
        }
        let major = major
            .parse::<u32>()
            .map_err(|_| "major version does not fit in u32".to_string())?;
        let minor = minor
            .parse::<u32>()
            .map_err(|_| "minor version does not fit in u32".to_string())?;
        Ok(Self { major, minor })
    }
}

impl fmt::Display for GlibcVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

impl FromStr for GlibcVersion {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}
