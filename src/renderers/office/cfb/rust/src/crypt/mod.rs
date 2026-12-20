//! Protected Office files: the key from the password, and the document with the key.

mod binary;
mod package;

pub use binary::{BinaryKey, XorKey};
pub use package::decrypt_office;

use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};

use crate::Error;

/// Excel protects files with this password when the user only asked for
/// "read-only recommended" or a protected workbook, and opens them without asking.
pub const DEFAULT_PASSWORD: &str = "VelvetSweatshop";

const NEEDED: Error = Error::Password("This file is protected with a password.");
const WRONG: Error = Error::Password("That password does not open this file.");
const BROKEN: Error = Error::Damaged("The file is damaged: how it is protected cannot be read.");
const UNKNOWN: Error = Error::Unsupported("This file is protected in a way UniView does not know.");

/// Try the given password, or the one Excel uses by itself.
fn with_password<T>(password: Option<&str>, open: impl Fn(&str) -> Result<T, Error>) -> Result<T, Error> {
    match password {
        Some(password) => open(password).or_else(|error| if error == WRONG { open_default(&open) } else { Err(error) }),
        None => open_default(&open).map_err(|error| if error == WRONG { NEEDED } else { error }),
    }
}

fn open_default<T>(open: &impl Fn(&str) -> Result<T, Error>) -> Result<T, Error> {
    open(DEFAULT_PASSWORD)
}

/// A password as it goes into a hash. Word uses at most 255 characters.
fn utf16(password: &str) -> Vec<u8> {
    password.encode_utf16().take(255).flat_map(u16::to_le_bytes).collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hash {
    Md5,
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    fn named(name: &str) -> Option<Hash> {
        Some(match name {
            "MD5" => Hash::Md5,
            "SHA1" | "SHA-1" => Hash::Sha1,
            "SHA256" | "SHA-256" => Hash::Sha256,
            "SHA384" | "SHA-384" => Hash::Sha384,
            "SHA512" | "SHA-512" => Hash::Sha512,
            _ => return None,
        })
    }

    fn of(self, parts: &[&[u8]]) -> Vec<u8> {
        fn run<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
            let mut digest = D::new();
            parts.iter().for_each(|part| digest.update(part));
            digest.finalize().to_vec()
        }
        match self {
            Hash::Md5 => run::<Md5>(parts),
            Hash::Sha1 => run::<Sha1>(parts),
            Hash::Sha256 => run::<Sha256>(parts),
            Hash::Sha384 => run::<Sha384>(parts),
            Hash::Sha512 => run::<Sha512>(parts),
        }
    }

    /// Hash over and over, which makes trying passwords slow.
    fn spin(self, start: Vec<u8>, rounds: u32) -> Vec<u8> {
        fn run<D: Digest>(mut hash: Vec<u8>, rounds: u32) -> Vec<u8> {
            for round in 0..rounds {
                let mut digest = D::new();
                digest.update(round.to_le_bytes());
                digest.update(&hash);
                hash.copy_from_slice(&digest.finalize());
            }
            hash
        }
        match self {
            Hash::Md5 => run::<Md5>(start, rounds),
            Hash::Sha1 => run::<Sha1>(start, rounds),
            Hash::Sha256 => run::<Sha256>(start, rounds),
            Hash::Sha384 => run::<Sha384>(start, rounds),
            Hash::Sha512 => run::<Sha512>(start, rounds),
        }
    }
}
