//! Protected `.doc`, `.xls` and `.ppt`: RC4 with a key from the password, and
//! the older XOR of Excel ([MS-OFFCRYPTO] 2.3.5 to 2.3.7).

use super::{utf16, with_password, Hash, BROKEN, UNKNOWN, WRONG};
use crate::container::{u16_at, u32_at};
use crate::Error;

/// The key of an old Office file. The programs change the cipher's key every
/// few hundred bytes: a "block" of 512 bytes in Word and 1024 in Excel, and a
/// stored object in PowerPoint.
pub struct BinaryKey {
    hash: Hash,
    /// What every block's key is made from.
    base: Vec<u8>,
    key_bytes: usize,
}

impl BinaryKey {
    /// `info` starts with the version of the protection, two 16-bit numbers:
    ///
    /// - `.xls`: record `FilePass` after its first 16-bit number, which is 1 for RC4;
    /// - `.doc`: the start of the table stream, `lKey` bytes, when `fEncrypted`
    ///   is set and `fObfuscated` is not;
    /// - `.ppt`: the record `CryptSession10Container`.
    ///
    /// Without a password, the one that Excel uses by itself is tried.
    pub fn open(info: &[u8], password: Option<&str>) -> Result<BinaryKey, Error> {
        let part = |from: usize, length: usize| info.get(from..from.checked_add(length)?).ok_or(BROKEN).ok();
        match (u16_at(info, 0).ok_or(BROKEN)?, u16_at(info, 2).ok_or(BROKEN)?) {
            (1, 1) => {
                let salt = part(4, 16).ok_or(BROKEN)?;
                let verifier = part(20, 32).ok_or(BROKEN)?;
                with_password(password, |password| {
                    let start = Hash::Md5.of(&[&utf16(password)]);
                    let mixed = [&start[..5], salt].concat().repeat(16);
                    let mut base = Hash::Md5.of(&[&mixed]);
                    base.truncate(5);
                    BinaryKey { hash: Hash::Md5, base, key_bytes: 16 }.checked(verifier, 16)
                })
            }
            (2..=4, 2) => {
                let header = u32_at(info, 8).ok_or(BROKEN)? as usize;
                if !matches!(u32_at(info, 20), Some(0x6801 | 0)) {
                    return Err(UNKNOWN);
                }
                let key_bytes = match u32_at(info, 28).ok_or(BROKEN)? {
                    0 => 5,
                    bits @ 40..=128 => bits as usize / 8,
                    _ => return Err(UNKNOWN),
                };
                let after = header.checked_add(12).ok_or(BROKEN)?;
                let salt = part(after.saturating_add(4), 16).ok_or(BROKEN)?;
                // The length of the hash stands between the two halves.
                let verifier = part(after.saturating_add(20), 40).ok_or(BROKEN)?;
                let verifier = [&verifier[..16], &verifier[20..]].concat();
                with_password(password, |password| {
                    let base = Hash::Sha1.of(&[salt, &utf16(password)]);
                    BinaryKey { hash: Hash::Sha1, base, key_bytes }.checked(&verifier, 20)
                })
            }
            _ => Err(UNKNOWN),
        }
    }

    /// The verifier is 16 bytes and their hash, encrypted with the first block's key.
    fn checked(self, verifier: &[u8], hash_bytes: usize) -> Result<BinaryKey, Error> {
        let mut verifier = verifier.to_vec();
        self.cipher(0).apply(&mut verifier);
        let (value, hash) = verifier.split_at(16);
        if self.hash.of(&[value]) == hash[..hash_bytes] {
            Ok(self)
        } else {
            Err(WRONG)
        }
    }

    /// The cipher at the start of a block.
    pub fn cipher(&self, block: u32) -> Rc4 {
        let mut key = self.hash.of(&[&self.base, &block.to_le_bytes()]);
        key.truncate(self.key_bytes);
        if self.key_bytes == 5 {
            key.resize(16, 0); // a 40-bit key is filled up with zeros
        }
        Rc4::new(&key)
    }

    /// Decrypt a part of a stream, from `offset` in it on, whose key changes
    /// every `block` bytes. Excel leaves the headers of its records as they
    /// are, but counts them: decrypt each record's data by its own offset.
    pub fn decrypt(&self, offset: usize, block: usize, data: &mut [u8]) {
        let mut at = offset;
        let mut rest = data;
        while !rest.is_empty() {
            let inside = at % block;
            let (part, after) = rest.split_at_mut(rest.len().min(block - inside));
            let mut cipher = self.cipher((at / block) as u32);
            cipher.skip(inside);
            cipher.apply(part);
            at += part.len();
            rest = after;
        }
    }
}

/// The RC4 stream cipher.
pub struct Rc4 {
    state: [u8; 256],
    i: u8,
    j: u8,
}

impl Rc4 {
    fn new(key: &[u8]) -> Rc4 {
        let mut state: [u8; 256] = std::array::from_fn(|i| i as u8);
        let mut j = 0u8;
        for i in 0..256 {
            j = j.wrapping_add(state[i]).wrapping_add(key[i % key.len()]);
            state.swap(i, j as usize);
        }
        Rc4 { state, i: 0, j: 0 }
    }

    fn next(&mut self) -> u8 {
        self.i = self.i.wrapping_add(1);
        let a = self.state[self.i as usize];
        self.j = self.j.wrapping_add(a);
        let b = self.state[self.j as usize];
        self.state[self.i as usize] = b;
        self.state[self.j as usize] = a;
        self.state[a.wrapping_add(b) as usize]
    }

    pub fn skip(&mut self, bytes: usize) {
        for _ in 0..bytes {
            self.next();
        }
    }

    pub fn apply(&mut self, data: &mut [u8]) {
        for byte in data {
            *byte ^= self.next();
        }
    }
}

/// The oldest protection of `.xls` files: every byte is turned and XORed.
pub struct XorKey([u8; 16]);

impl XorKey {
    /// `key` and `verifier` are the two 16-bit numbers of the record `FilePass`,
    /// after the 0 that says it is this kind of protection (in Excel 5 and 95
    /// they are the whole record).
    pub fn open(key: u16, verifier: u16, password: Option<&str>) -> Result<XorKey, Error> {
        with_password(password, |password| {
            let password: Vec<u8> = password.chars().map(|c| if c as u32 <= 0xff { c as u8 } else { b'?' }).take(15).collect();
            if xor_verifier(&password) != verifier {
                return Err(WRONG);
            }
            const FILL: [u8; 15] =
                [0xbb, 0xff, 0xff, 0xba, 0xff, 0xff, 0xb9, 0x80, 0x00, 0xbe, 0x0f, 0x00, 0xbf, 0x0f, 0x00];
            let mut pad = [0u8; 16];
            pad.iter_mut().zip(password.iter().chain(&FILL)).for_each(|(pad, byte)| *pad = *byte);
            for (i, byte) in pad.iter_mut().enumerate() {
                *byte = (*byte ^ key.to_le_bytes()[i % 2]).rotate_left(2);
            }
            Ok(XorKey(pad))
        })
    }

    /// Decrypt the whole data of a record, which starts at `offset` in the stream.
    /// Excel leaves the headers of records as they are.
    pub fn decrypt(&self, offset: usize, data: &mut [u8]) {
        let first = offset + data.len();
        for (i, byte) in data.iter_mut().enumerate() {
            *byte = byte.rotate_left(3) ^ self.0[(first + i) % 16];
        }
    }
}

fn xor_verifier(password: &[u8]) -> u16 {
    if password.is_empty() {
        return 0;
    }
    let turn = |value: u16| (value >> 14 & 1) | (value << 1 & 0x7fff);
    let mixed = password.iter().rev().fold(0, |value, &byte| turn(value) ^ byte as u16);
    turn(mixed) ^ password.len() as u16 ^ 0xce4b
}
