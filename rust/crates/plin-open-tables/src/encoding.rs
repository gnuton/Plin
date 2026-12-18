use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use sha2::{Digest, Sha256};

use crate::error::FeedError;

/// Encodes bytes using standard padded base64 (RFC 4648 section 4).
pub fn encode_base64_standard(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// Decodes strict canonical standard padded base64.
///
/// Unpadded input, URL-safe alphabets, whitespace, and non-canonical trailing
/// bits are rejected by comparing with the canonical re-encoding.
pub fn decode_base64_standard(input: &str, field: &str) -> Result<Vec<u8>, FeedError> {
    let bytes = STANDARD
        .decode(input)
        .map_err(|error| FeedError::InvalidBase64 {
            field: field.to_string(),
            reason: error.to_string(),
        })?;
    if STANDARD.encode(&bytes) != input {
        return Err(FeedError::InvalidBase64 {
            field: field.to_string(),
            reason: "must be canonical standard padded base64".to_string(),
        });
    }
    Ok(bytes)
}

pub fn encode_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

pub fn decode_lower_hex(
    input: &str,
    expected_bytes: usize,
    field: &str,
) -> Result<Vec<u8>, FeedError> {
    if input.len() != expected_bytes * 2 {
        return Err(FeedError::ManifestInvalid {
            field: field.to_string(),
            message: format!(
                "expected {} lowercase hexadecimal characters, found {}",
                expected_bytes * 2,
                input.len()
            ),
        });
    }
    if !input
        .bytes()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(FeedError::ManifestInvalid {
            field: field.to_string(),
            message: "must be lowercase hexadecimal".to_string(),
        });
    }
    let mut output = Vec::with_capacity(expected_bytes);
    let bytes = input.as_bytes();
    for pair in bytes.as_chunks::<2>().0 {
        let high = nibble(pair[0]);
        let low = nibble(pair[1]);
        output.push((high << 4) | low);
    }
    Ok(output)
}

fn nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => unreachable!("validated lowercase hexadecimal"),
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    encode_lower_hex(&Sha256::digest(bytes))
}

pub fn is_lower_hex(value: &str, expected_bytes: usize) -> bool {
    value.len() == expected_bytes * 2
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip_requires_canonical_padding() {
        let encoded = encode_base64_standard(b"abc");
        assert_eq!(encoded, "YWJj");
        assert_eq!(decode_base64_standard(&encoded, "test").unwrap(), b"abc");
        let padded = encode_base64_standard(&[0u8; 32]);
        assert!(padded.ends_with('='));
        assert_eq!(decode_base64_standard(&padded, "test").unwrap().len(), 32);
        let unpadded = padded.trim_end_matches('=');
        assert!(decode_base64_standard(unpadded, "test").is_err());
        assert!(decode_base64_standard("!!!!", "test").is_err());
    }

    #[test]
    fn hex_helpers_validate_lowercase() {
        let digest = sha256_hex(b"abc");
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(is_lower_hex(&digest, 32));
        assert!(!is_lower_hex(&digest.to_uppercase(), 32));
        assert_eq!(decode_lower_hex(&digest, 32, "sha256").unwrap().len(), 32);
        assert!(decode_lower_hex("ABCD", 2, "sha256").is_err());
    }
}
