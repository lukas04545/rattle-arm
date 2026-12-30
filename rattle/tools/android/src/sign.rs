// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! APK Signature Scheme v2, with ECDSA over P-256 and SHA-256.
//!
//! See <https://source.android.com/docs/security/features/apksigning/v2>.

use crate::zip::Parts;
use p256::ecdsa::{signature::Signer, DerSignature, SigningKey};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::Path;

const ECDSA_WITH_SHA256: u32 = 0x0201;
const CHUNK: usize = 1 << 20;

// ---- The key

/// Reads the key in this file, or makes one. An update has to have the key of the app that it replaces.
pub fn key_from(path: &Path) -> Result<SigningKey, String> {
    let describe = |error: std::io::Error| format!("{}: {error}", path.display());
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let digits = text.trim();
            let bytes: Option<Vec<u8>> = (digits.len() == 64 && digits.is_ascii())
                .then(|| (0..32).map(|i| u8::from_str_radix(&digits[2 * i..2 * i + 2], 16).ok()).collect())
                .flatten();
            bytes
                .and_then(|it| SigningKey::from_slice(&it).ok())
                .ok_or_else(|| format!("{} isn't a key that this tool made", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let key = loop {
                let mut bytes = [0; 32];
                getrandom::getrandom(&mut bytes).map_err(|error| error.to_string())?;
                // All but very few numbers are keys.
                if let Ok(key) = SigningKey::from_slice(&bytes) {
                    break key;
                }
            };
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder).map_err(describe)?;
            }
            let text: String = key.to_bytes().iter().map(|it| format!("{it:02x}")).collect();
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(path).map_err(describe)?;
            writeln!(file, "{text}").map_err(describe)?;
            eprintln!("made a new signing key, {}. Keep it: updates of an app need the same one.", path.display());
            Ok(key)
        }
        Err(error) => Err(describe(error)),
    }
}

// ---- A certificate, in DER. Android only looks at whose key it has.

fn der(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    match content.len() {
        size @ 0..=127 => out.push(size as u8),
        size @ 128..=255 => out.extend([0x81, size as u8]),
        size => out.extend([0x82, (size >> 8) as u8, size as u8]),
    }
    out.extend(content);
    out
}

fn sequence(parts: &[&[u8]]) -> Vec<u8> {
    der(0x30, &parts.concat())
}

/// A bit string of whole bytes.
fn bits(bytes: &[u8]) -> Vec<u8> {
    der(0x03, &[&[0], bytes].concat())
}

fn public_key(key: &SigningKey) -> Vec<u8> {
    // id-ecPublicKey, prime256v1
    let algorithm = sequence(&[
        &[0x06, 7, 0x2a, 0x86, 0x48, 0xce, 0x3d, 2, 1],
        &[0x06, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7],
    ]);
    sequence(&[&algorithm, &bits(key.verifying_key().to_encoded_point(false).as_bytes())])
}

fn certificate(key: &SigningKey) -> Vec<u8> {
    let algorithm = sequence(&[&[0x06, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 3, 2]]);
    let common_name = sequence(&[&[0x06, 3, 0x55, 4, 3], &der(0x0c, b"Rattle")]);
    let name = sequence(&[&der(0x31, &common_name)]);
    let validity = sequence(&[&der(0x17, b"200101000000Z"), &der(0x18, b"20991231235959Z")]);
    let version = der(0xa0, &der(0x02, &[2]));
    let serial = der(0x02, &[1]);
    let body = sequence(&[&version, &serial, &algorithm, &name, &validity, &name, &public_key(key)]);
    let signature: DerSignature = key.sign(&body);
    sequence(&[&body, &algorithm, &bits(signature.as_bytes())])
}

// ---- The signing block

/// Each part, and then all of them, with its length before it.
fn prefixed(parts: &[&[u8]]) -> Vec<u8> {
    let content = parts.concat();
    [&(content.len() as u32).to_le_bytes(), &content[..]].concat()
}

/// The digest of the file, a MiB at a time. `parts` leaves out the signing block.
fn digest(parts: &Parts) -> Vec<u8> {
    let chunks: Vec<[u8; 32]> = [&parts.entries, &parts.directory, &parts.end]
        .iter()
        .flat_map(|part| part.chunks(CHUNK))
        .map(|chunk| {
            let mut hash = Sha256::new();
            hash.update([0xa5]);
            hash.update((chunk.len() as u32).to_le_bytes());
            hash.update(chunk);
            hash.finalize().into()
        })
        .collect();
    let mut hash = Sha256::new();
    hash.update([0x5a]);
    hash.update((chunks.len() as u32).to_le_bytes());
    hash.update(chunks.concat());
    hash.finalize().to_vec()
}

/// The signed file.
pub fn sign(mut parts: Parts, key: &SigningKey) -> Vec<u8> {
    let algorithm = ECDSA_WITH_SHA256.to_le_bytes();
    // At this point the end's record has the offset that the digest is to see, which is the block's start.
    let digests = prefixed(&[&prefixed(&[&algorithm, &prefixed(&[&digest(&parts)])])]);
    let certificates = prefixed(&[&prefixed(&[&certificate(key)])]);
    let signed = [digests, certificates, prefixed(&[])].concat();
    let signature: DerSignature = key.sign(&signed);
    let signatures = prefixed(&[&prefixed(&[&algorithm, &prefixed(&[signature.as_bytes()])])]);
    let signer = prefixed(&[&prefixed(&[&signed]), &signatures, &prefixed(&[&public_key(key)])]);
    let scheme = prefixed(&[&signer]);

    let pair = [&(scheme.len() as u64 + 4).to_le_bytes()[..], &0x7109_871au32.to_le_bytes(), &scheme].concat();
    let size = (pair.len() as u64 + 24).to_le_bytes();
    let block = [&size[..], &pair, &size, b"APK Sig Block 42"].concat();

    let directory_start = (parts.entries.len() + block.len()) as u32;
    parts.end[16..20].copy_from_slice(&directory_start.to_le_bytes());
    [parts.entries, block, parts.directory, parts.end].concat()
}
