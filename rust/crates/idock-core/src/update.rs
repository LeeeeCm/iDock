use base64::Engine;
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use p256::pkcs8::DecodePublicKey;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::Read;

pub const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/LeeeeCm/iDock/releases/latest";
const MARKER: &str = "<!-- idock-update-v1 ";
const MAX_SIZE: u64 = 256 * 1024 * 1024;
const EMBEDDED_SPKI_B64: &str = include_str!("../../../../src/update-key.spki");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

const fn version_number(part: &str) -> u32 {
    let bytes = part.as_bytes();
    let mut result = 0u32;
    let mut i = 0;
    while i < bytes.len() {
        assert!(bytes[i].is_ascii_digit());
        result = result * 10 + (bytes[i] - b'0') as u32;
        i += 1;
    }
    result
}

impl SemVer {
    pub const CURRENT: Self = Self {
        major: version_number(env!("CARGO_PKG_VERSION_MAJOR")),
        minor: version_number(env!("CARGO_PKG_VERSION_MINOR")),
        patch: version_number(env!("CARGO_PKG_VERSION_PATCH")),
    };

    pub fn parse_exact(tag: &str) -> Option<Self> {
        let mut parts = tag.split('.');
        let major: u32 = parts.next()?.parse().ok()?;
        let minor: u32 = parts.next()?.parse().ok()?;
        let patch: u32 = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        let v = Self { major, minor, patch };
        if v.to_string() == tag { Some(v) } else { None }
    }
}

impl std::fmt::Display for SemVer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    InvalidMetadata(&'static str),
    InvalidSignature,
    InvalidFile(&'static str),
    Io(String),
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidMetadata(s) => write!(f, "invalid release metadata: {s}"),
            Self::InvalidSignature => write!(f, "invalid release signature"),
            Self::InvalidFile(s) => write!(f, "invalid installer file: {s}"),
            Self::Io(s) => write!(f, "io error: {s}"),
        }
    }
}

impl std::error::Error for UpdateError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePackage {
    pub version: SemVer,
    pub size: u64,
    pub sha256: [u8; 32],
    pub url: String,
}

#[derive(Deserialize)]
struct UpdateRecord {
    version: String,
    size: i64,
    sha256: String,
    signature: String,
}

impl UpdatePackage {
    pub fn embedded_key() -> Result<VerifyingKey, UpdateError> {
        let der = base64::engine::general_purpose::STANDARD
            .decode(EMBEDDED_SPKI_B64.trim())
            .map_err(|_| UpdateError::InvalidMetadata("bad embedded key"))?;
        VerifyingKey::from_public_key_der(&der)
            .map_err(|_| UpdateError::InvalidMetadata("bad spki key"))
    }

    pub fn parse(notes: &str, tag: &str) -> Result<Self, UpdateError> {
        let key = Self::embedded_key()?;
        Self::verify(notes, tag, &key)
    }

    pub fn verify(notes: &str, tag: &str, key: &VerifyingKey) -> Result<Self, UpdateError> {
        let start = notes
            .find(MARKER)
            .ok_or(UpdateError::InvalidMetadata("missing marker"))?;
        if notes.rfind(MARKER) != Some(start) {
            return Err(UpdateError::InvalidMetadata("duplicate marker"));
        }
        let rest = &notes[start..];
        let end_rel = rest
            .find(" -->")
            .ok_or(UpdateError::InvalidMetadata("unterminated marker"))?;
        if end_rel > 2048 {
            return Err(UpdateError::InvalidMetadata("oversized marker"));
        }
        let json_slice = &rest[MARKER.len()..end_rel];
        let rec: UpdateRecord = serde_json::from_str(json_slice)
            .map_err(|_| UpdateError::InvalidMetadata("bad json"))?;
        if rec.version != tag {
            return Err(UpdateError::InvalidMetadata("tag mismatch"));
        }
        let version =
            SemVer::parse_exact(&rec.version).ok_or(UpdateError::InvalidMetadata("bad version"))?;
        if rec.size <= 0 || (rec.size as u64) > MAX_SIZE {
            return Err(UpdateError::InvalidMetadata("bad size"));
        }
        let hash = decode_lower_hex32(&rec.sha256)
            .ok_or(UpdateError::InvalidMetadata("bad sha256 hex"))?;

        let sig_bytes = base64::engine::general_purpose::STANDARD
            .decode(rec.signature.trim())
            .map_err(|_| UpdateError::InvalidSignature)?;
        // IEEE P1363 fixed 64-byte concatenation (r || s) matching C# DSASignatureFormat.IeeeP1363FixedFieldConcatenation.
        let sig = Signature::from_slice(&sig_bytes).map_err(|_| UpdateError::InvalidSignature)?;
        let message = format!(
            "iDock/win-x64/v1\n{}\n{}\n{}",
            rec.version, rec.size, rec.sha256
        );
        key.verify(message.as_bytes(), &sig)
            .map_err(|_| UpdateError::InvalidSignature)?;

        let url = format!(
            "https://github.com/LeeeeCm/iDock/releases/download/{version}/iDock-{version}-Setup-x64.exe"
        );
        Ok(Self {
            version,
            size: rec.size as u64,
            sha256: hash,
            url,
        })
    }

    pub fn verify_reader<R: Read>(&self, mut reader: R, expected_len: u64) -> Result<(), UpdateError> {
        if expected_len != self.size {
            return Err(UpdateError::InvalidFile("size mismatch"));
        }
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 65536];
        let mut total = 0u64;
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| UpdateError::Io(e.to_string()))?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > self.size {
                return Err(UpdateError::InvalidFile("oversized stream"));
            }
            hasher.update(&buf[..n]);
        }
        if total != self.size {
            return Err(UpdateError::InvalidFile("truncated stream"));
        }
        let actual: [u8; 32] = hasher.finalize().into();
        if !ct_eq32(&self.sha256, &actual) {
            return Err(UpdateError::InvalidFile("sha256 mismatch"));
        }
        Ok(())
    }
}

fn ct_eq32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

fn decode_lower_hex32(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let bytes = hex.as_bytes();
    let mut out = [0u8; 32];
    for i in 0..32 {
        let hi = lower_hex_nibble(bytes[i * 2])?;
        let lo = lower_hex_nibble(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn lower_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Signer;
    use p256::ecdsa::SigningKey;

    #[test]
    fn updater_matches_package_version() {
        assert_eq!(SemVer::CURRENT.to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn embedded_spki_loads_cleanly() {
        let key = UpdatePackage::embedded_key().expect("embedded SPKI must parse");
        assert_eq!(key.to_encoded_point(false).as_bytes().len(), 65);
    }

    #[test]
    fn signs_verifies_and_rejects_tampering() {
        let sk = SigningKey::from_bytes((&[7u8; 32]).into()).unwrap();
        let vk = VerifyingKey::from(&sk);

        let payload = b"fake-installer-binary-content";
        let digest = Sha256::digest(payload);
        let sha_hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        let msg = format!("iDock/win-x64/v1\n0.1.0\n{}\n{}", payload.len(), sha_hex);
        let sig: Signature = sk.sign(msg.as_bytes());
        let sig_b64 = base64::engine::general_purpose::STANDARD.encode(sig.to_bytes());
        let notes = format!(
            "Release notes\n<!-- idock-update-v1 {{\"version\":\"0.1.0\",\"size\":{},\"sha256\":\"{}\",\"signature\":\"{}\"}} -->",
            payload.len(),
            sha_hex,
            sig_b64
        );

        let pkg = UpdatePackage::verify(&notes, "0.1.0", &vk).expect("valid signature");
        assert_eq!(pkg.version, SemVer { major: 0, minor: 1, patch: 0 });
        assert!(pkg.verify_reader(&payload[..], payload.len() as u64).is_ok());

        // Reject tag mismatch, duplicate marker, tampered payload, wrong key.
        assert!(UpdatePackage::verify(&notes, "0.1.1", &vk).is_err());
        let dup = format!("{notes}\n{notes}");
        assert!(UpdatePackage::verify(&dup, "0.1.0", &vk).is_err());
        assert!(pkg.verify_reader(&b"tampered"[..], payload.len() as u64).is_err());
        let other = VerifyingKey::from(&SigningKey::from_bytes((&[9u8; 32]).into()).unwrap());
        assert!(UpdatePackage::verify(&notes, "0.1.0", &other).is_err());
    }
}
