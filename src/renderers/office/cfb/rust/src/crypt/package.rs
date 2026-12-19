//! Protected `.docx`, `.xlsx` and `.pptx`: a compound file with the document
//! as one encrypted stream ([MS-OFFCRYPTO] 2.3.4).

use aes::cipher::{array::Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use aes::{Aes128, Aes192, Aes256};

use super::{utf16, with_password, Hash, BROKEN, UNKNOWN, WRONG};
use crate::container::{u16_at, u32_at};
use crate::text::base64_value;
use crate::{CompoundFile, Error};

/// The most rounds Office accepts; more would only keep the page waiting.
const MAX_ROUNDS: u32 = 10_000_000;
const SEGMENT: usize = 4096;

/// Open a protected `.docx`, `.xlsx` or `.pptx` ([`crate::Kind::Protected`]) and give the
/// file inside, a zip. Without a password, the one that Excel uses by itself
/// is tried. Fails with [`Error::Password`] when a password is needed or wrong.
///
/// Takes a tenth of a second or so on purpose: the format makes trying passwords slow.
pub fn decrypt_office<D: AsRef<[u8]>>(file: &CompoundFile<D>, password: Option<&str>) -> Result<Vec<u8>, Error> {
    let info = file.read("EncryptionInfo")?;
    let package = file.read("EncryptedPackage")?;
    let size = u32_at(&package, 0).ok_or(BROKEN)? as usize;
    let encrypted = package.get(8..).ok_or(BROKEN)?;
    let (major, minor) = (u16_at(&info, 0).ok_or(BROKEN)?, u16_at(&info, 2).ok_or(BROKEN)?);
    let mut document = match (major, minor) {
        (4, 4) => {
            let agile = Agile::parse(info.get(8..).unwrap_or(&[]))?;
            let key = with_password(password, |password| agile.key(password))?;
            agile.decrypt(&key, encrypted)?
        }
        (2..=4, 2) => {
            let standard = Standard::parse(info.get(8..).unwrap_or(&[]))?;
            let key = with_password(password, |password| standard.key(password))?;
            let mut data = whole_blocks(encrypted).to_vec();
            Aes::new(&key).ok_or(UNKNOWN)?.decrypt_blocks(&mut data);
            data
        }
        _ => return Err(UNKNOWN),
    };
    document.truncate(size);
    Ok(document)
}

fn whole_blocks(data: &[u8]) -> &[u8] {
    &data[..data.len() / 16 * 16]
}

enum Aes {
    Bits128(Aes128),
    Bits192(Aes192),
    Bits256(Aes256),
}

impl Aes {
    fn new(key: &[u8]) -> Option<Aes> {
        Some(match key.len() {
            16 => Aes::Bits128(Aes128::new_from_slice(key).ok()?),
            24 => Aes::Bits192(Aes192::new_from_slice(key).ok()?),
            32 => Aes::Bits256(Aes256::new_from_slice(key).ok()?),
            _ => return None,
        })
    }

    /// Every block for itself; `data` is whole blocks.
    fn decrypt_blocks(&self, data: &mut [u8]) {
        let (blocks, _) = Array::slice_as_chunks_mut(data);
        match self {
            Aes::Bits128(aes) => aes.decrypt_blocks(blocks),
            Aes::Bits192(aes) => aes.decrypt_blocks(blocks),
            Aes::Bits256(aes) => aes.decrypt_blocks(blocks),
        }
    }

    fn encrypt_block(&self, block: &mut [u8; 16]) {
        let block = block.into();
        match self {
            Aes::Bits128(aes) => aes.encrypt_block(block),
            Aes::Bits192(aes) => aes.encrypt_block(block),
            Aes::Bits256(aes) => aes.encrypt_block(block),
        }
    }

    /// Blocks chained by the encrypted text of the one before.
    fn decrypt_chained(&self, start: [u8; 16], data: &[u8]) -> Vec<u8> {
        let data = whole_blocks(data);
        let mut out = data.to_vec();
        self.decrypt_blocks(&mut out);
        let before = start.iter().chain(data);
        out.iter_mut().zip(before).for_each(|(byte, before)| *byte ^= before);
        out
    }

    /// A stream cipher made of the block cipher, one byte at a time.
    fn decrypt_feedback(&self, mut register: [u8; 16], data: &[u8]) -> Vec<u8> {
        data.iter()
            .map(|&byte| {
                let mut pad = register;
                self.encrypt_block(&mut pad);
                register.rotate_left(1);
                register[15] = byte;
                byte ^ pad[0]
            })
            .collect()
    }
}

/// The protection of Office 2007: AES with a key from 50 000 rounds of SHA-1.
struct Standard<'a> {
    key_bytes: usize,
    salt: &'a [u8],
    verifier: &'a [u8],
    verifier_hash: &'a [u8],
}

impl<'a> Standard<'a> {
    /// `info` starts at the length of the header.
    fn parse(info: &'a [u8]) -> Result<Self, Error> {
        let header_size = u32_at(info, 0).ok_or(BROKEN)? as usize;
        let algorithm = u32_at(info, 12).ok_or(BROKEN)?;
        let bits = u32_at(info, 20).ok_or(BROKEN)?;
        let key_bytes = match (algorithm, bits) {
            (0x660e, _) | (0, 0 | 128) => 16,
            (0x660f, _) | (0, 192) => 24,
            (0x6610, _) | (0, 256) => 32,
            _ => return Err(UNKNOWN),
        };
        let verifier = info.get(4..).and_then(|rest| rest.get(header_size..)).ok_or(BROKEN)?;
        let part = |from: usize, to: usize| verifier.get(from..to).ok_or(BROKEN);
        Ok(Standard { key_bytes, salt: part(4, 20)?, verifier: part(20, 36)?, verifier_hash: part(40, 72)? })
    }

    fn key(&self, password: &str) -> Result<Vec<u8>, Error> {
        let hash = Hash::Sha1.spin(Hash::Sha1.of(&[self.salt, &utf16(password)]), 50_000);
        let hash = Hash::Sha1.of(&[&hash, &0u32.to_le_bytes()]);
        let filled = |with: u8| {
            let mut pad = [with; 64];
            pad.iter_mut().zip(&hash).for_each(|(pad, byte)| *pad ^= byte);
            Hash::Sha1.of(&[&pad])
        };
        let mut key = [filled(0x36), filled(0x5c)].concat();
        key.truncate(self.key_bytes);

        let aes = Aes::new(&key).ok_or(UNKNOWN)?;
        let mut verifier = self.verifier.to_vec();
        let mut expected = self.verifier_hash.to_vec();
        aes.decrypt_blocks(&mut verifier);
        aes.decrypt_blocks(&mut expected);
        if Hash::Sha1.of(&[&verifier]) != expected[..20] {
            return Err(WRONG);
        }
        Ok(key)
    }
}

/// How a piece of data is encrypted: an element with these attributes.
struct Cipher {
    salt: Vec<u8>,
    hash: Hash,
    key_bytes: usize,
    feedback: bool,
}

impl Cipher {
    fn parse(element: &str) -> Result<Cipher, Error> {
        let text = |name: &str| attribute(element, name).ok_or(BROKEN);
        if text("cipherAlgorithm")? != "AES" || attribute(element, "blockSize").is_some_and(|size| size != "16") {
            return Err(UNKNOWN);
        }
        let bits: usize = text("keyBits")?.parse().map_err(|_| BROKEN)?;
        if !matches!(bits, 128 | 192 | 256) {
            return Err(UNKNOWN);
        }
        Ok(Cipher {
            salt: base64(text("saltValue")?),
            hash: Hash::named(text("hashAlgorithm")?).ok_or(UNKNOWN)?,
            key_bytes: bits / 8,
            feedback: text("cipherChaining")? == "ChainingModeCFB",
        })
    }

    /// A key or starting value has the length the cipher needs, whatever the hash gives.
    fn fit(mut bytes: Vec<u8>, length: usize) -> Vec<u8> {
        bytes.resize(length, 0x36);
        bytes
    }

    fn decrypt(&self, key: &[u8], start: Vec<u8>, data: &[u8]) -> Result<Vec<u8>, Error> {
        let aes = Aes::new(key).ok_or(UNKNOWN)?;
        let start: [u8; 16] = Self::fit(start, 16).try_into().map_err(|_| BROKEN)?;
        Ok(if self.feedback { aes.decrypt_feedback(start, data) } else { aes.decrypt_chained(start, data) })
    }
}

/// The protection of Office 2010 and later, described by a piece of XML.
struct Agile {
    data: Cipher,
    password: Cipher,
    rounds: u32,
    verifier: Vec<u8>,
    verifier_hash: Vec<u8>,
    key: Vec<u8>,
}

impl Agile {
    fn parse(xml: &[u8]) -> Result<Agile, Error> {
        let xml = String::from_utf8_lossy(xml);
        // The whole document is a handful of elements without text, so looking
        // for the two that matter is all the XML reading it needs.
        let elements = || xml.split('<').map(|element| element.split('>').next().unwrap_or(""));
        let data = elements().find(|e| name_of(e) == "keyData").ok_or(BROKEN)?;
        // A file can also be opened with a certificate, which has a key of its own.
        let key = elements().find(|e| name_of(e) == "encryptedKey" && attribute(e, "spinCount").is_some()).ok_or(UNKNOWN)?;
        let bytes = |name: &str| attribute(key, name).map(base64).ok_or(BROKEN);
        let rounds = attribute(key, "spinCount").and_then(|count| count.parse().ok()).ok_or(BROKEN)?;
        if rounds > MAX_ROUNDS {
            return Err(UNKNOWN);
        }
        Ok(Agile {
            data: Cipher::parse(data)?,
            password: Cipher::parse(key)?,
            rounds,
            verifier: bytes("encryptedVerifierHashInput")?,
            verifier_hash: bytes("encryptedVerifierHashValue")?,
            key: bytes("encryptedKeyValue")?,
        })
    }

    fn key(&self, password: &str) -> Result<Vec<u8>, Error> {
        let Cipher { hash, salt, key_bytes, .. } = &self.password;
        let spun = hash.spin(hash.of(&[salt, &utf16(password)]), self.rounds);
        // Each of the three values has a key of its own.
        let open = |purpose: [u8; 8], data: &[u8]| {
            self.password.decrypt(&Cipher::fit(hash.of(&[&spun, &purpose]), *key_bytes), salt.clone(), data)
        };
        let verifier = open([0xfe, 0xa7, 0xd2, 0x76, 0x3b, 0x4b, 0x9e, 0x79], &self.verifier)?;
        let expected = open([0xd7, 0xaa, 0x0f, 0x6d, 0x30, 0x61, 0x34, 0x4e], &self.verifier_hash)?;
        let found = hash.of(&[verifier.get(..salt.len()).unwrap_or(&verifier)]);
        if !expected.starts_with(&found) {
            return Err(WRONG);
        }
        let mut key = open([0x14, 0x6e, 0x0b, 0xe7, 0xab, 0xac, 0xd0, 0xd6], &self.key)?;
        key.truncate(self.data.key_bytes);
        if key.len() < self.data.key_bytes {
            return Err(BROKEN);
        }
        Ok(key)
    }

    fn decrypt(&self, key: &[u8], encrypted: &[u8]) -> Result<Vec<u8>, Error> {
        let mut document = Vec::with_capacity(encrypted.len());
        for (number, segment) in encrypted.chunks(SEGMENT).enumerate() {
            let start = self.data.hash.of(&[&self.data.salt, &(number as u32).to_le_bytes()]);
            document.extend(self.data.decrypt(key, start, segment)?);
        }
        Ok(document)
    }
}

/// Name of an element without its namespace.
fn name_of(element: &str) -> &str {
    let name = element.split([' ', '\t', '\r', '\n', '/']).next().unwrap_or("");
    name.rsplit(':').next().unwrap_or(name)
}

fn attribute<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    element.match_indices(name).find_map(|(at, _)| {
        let starts = element[..at].ends_with(char::is_whitespace);
        let rest = element[at + name.len()..].trim_start().strip_prefix('=')?.trim_start();
        let quote = rest.chars().next().filter(|&c| starts && matches!(c, '"' | '\''))?;
        rest[1..].split(quote).next()
    })
}

fn base64(text: &str) -> Vec<u8> {
    let (mut bits, mut held) = (0u32, 0);
    let mut out = Vec::new();
    for value in text.bytes().filter_map(base64_value) {
        bits = bits << 6 | value as u32;
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    out
}
