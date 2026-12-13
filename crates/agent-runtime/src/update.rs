//! Update manifest format and verifier (plan §25, infrastructure/update).
//!
//! The manifest is a small JSON document published with each release. The
//! verifier checks structure, version ordering, artifact size and SHA-256
//! before anything is executed or installed. Signature verification is
//! deliberately *not* claimed here: until release signing exists (see
//! infrastructure/signing), a manifest alone proves integrity against the
//! manifest, not publisher authenticity — the UI must say so.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Manifest schema version understood by this verifier.
pub const UPDATE_MANIFEST_SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub schema: u32,
    /// Semantic version of the release, e.g. "0.2.0".
    pub version: String,
    /// Artifact file name (no path separators; enforced by the verifier).
    pub artifact: String,
    /// Lowercase hex SHA-256 of the artifact bytes.
    pub sha256: String,
    pub size_bytes: u64,
    /// Epoch ms the release was published.
    pub released_at: i64,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum UpdateError {
    #[error("manifest is not valid JSON: {0}")]
    Parse(String),
    #[error("unsupported manifest schema {0} (this build understands {UPDATE_MANIFEST_SCHEMA})")]
    Schema(u32),
    #[error("invalid version {0:?}: expected MAJOR.MINOR.PATCH")]
    Version(String),
    #[error("artifact name {0:?} must be a plain file name")]
    ArtifactName(String),
    #[error("sha256 field is not 64 lowercase hex characters")]
    Sha256Format,
    #[error("artifact size mismatch: manifest {expected}, actual {actual}")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("artifact sha256 mismatch: manifest {expected}, actual {actual}")]
    Sha256Mismatch { expected: String, actual: String },
}

/// Parse "MAJOR.MINOR.PATCH" (pre-release suffixes are rejected rather than
/// ordered incorrectly).
pub fn parse_version(version: &str) -> Result<(u64, u64, u64), UpdateError> {
    let mut parts = version.trim().split('.');
    let mut next = || {
        parts
            .next()
            .and_then(|p| p.parse::<u64>().ok())
            .ok_or_else(|| UpdateError::Version(version.to_string()))
    };
    let parsed = (next()?, next()?, next()?);
    if parts.next().is_some() {
        return Err(UpdateError::Version(version.to_string()));
    }
    Ok(parsed)
}

/// True when `candidate` is strictly newer than `current`.
pub fn is_newer(candidate: &str, current: &str) -> Result<bool, UpdateError> {
    Ok(parse_version(candidate)? > parse_version(current)?)
}

pub fn parse_manifest(json: &str) -> Result<UpdateManifest, UpdateError> {
    let manifest: UpdateManifest =
        serde_json::from_str(json).map_err(|e| UpdateError::Parse(e.to_string()))?;
    if manifest.schema != UPDATE_MANIFEST_SCHEMA {
        return Err(UpdateError::Schema(manifest.schema));
    }
    parse_version(&manifest.version)?;
    if manifest.artifact.is_empty()
        || manifest.artifact.contains('/')
        || manifest.artifact.contains('\\')
        || manifest.artifact.contains("..")
    {
        return Err(UpdateError::ArtifactName(manifest.artifact.clone()));
    }
    if manifest.sha256.len() != 64
        || !manifest
            .sha256
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    {
        return Err(UpdateError::Sha256Format);
    }
    Ok(manifest)
}

/// Verify downloaded artifact bytes against the manifest. Nothing is
/// installed by this function; it only answers "are these the bytes the
/// manifest describes".
pub fn verify_artifact(manifest: &UpdateManifest, bytes: &[u8]) -> Result<(), UpdateError> {
    if bytes.len() as u64 != manifest.size_bytes {
        return Err(UpdateError::SizeMismatch {
            expected: manifest.size_bytes,
            actual: bytes.len() as u64,
        });
    }
    let actual = hex::encode(Sha256::digest(bytes));
    if actual != manifest.sha256 {
        return Err(UpdateError::Sha256Mismatch {
            expected: manifest.sha256.clone(),
            actual,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest_for(bytes: &[u8]) -> UpdateManifest {
        UpdateManifest {
            schema: UPDATE_MANIFEST_SCHEMA,
            version: "0.2.0".into(),
            artifact: "endpoint-intelligence-setup.exe".into(),
            sha256: hex::encode(Sha256::digest(bytes)),
            size_bytes: bytes.len() as u64,
            released_at: 1_700_000_000_000,
            notes: "test".into(),
        }
    }

    #[test]
    fn verify_round_trip_and_tamper_detection() {
        let bytes = b"installer-bytes";
        let manifest = manifest_for(bytes);
        let json = serde_json::to_string(&manifest).unwrap();
        let parsed = parse_manifest(&json).unwrap();
        assert!(verify_artifact(&parsed, bytes).is_ok());
        assert!(matches!(
            verify_artifact(&parsed, b"installer-byteX"),
            Err(UpdateError::Sha256Mismatch { .. })
        ));
        assert!(matches!(
            verify_artifact(&parsed, b"short"),
            Err(UpdateError::SizeMismatch { .. })
        ));
    }

    #[test]
    fn version_ordering() {
        assert!(is_newer("0.2.0", "0.1.9").unwrap());
        assert!(!is_newer("0.1.0", "0.1.0").unwrap());
        assert!(!is_newer("0.1.0", "1.0.0").unwrap());
        assert!(is_newer("1.0", "0.1.0").is_err());
        assert!(is_newer("1.0.0-beta", "0.1.0").is_err());
    }

    #[test]
    fn manifest_validation() {
        let mut m = manifest_for(b"x");
        m.artifact = "../evil.exe".into();
        assert!(parse_manifest(&serde_json::to_string(&m).unwrap()).is_err());
        let mut m = manifest_for(b"x");
        m.sha256 = "XYZ".into();
        assert!(matches!(
            parse_manifest(&serde_json::to_string(&m).unwrap()),
            Err(UpdateError::Sha256Format)
        ));
        let mut m = manifest_for(b"x");
        m.schema = 99;
        assert!(matches!(
            parse_manifest(&serde_json::to_string(&m).unwrap()),
            Err(UpdateError::Schema(99))
        ));
    }
}
