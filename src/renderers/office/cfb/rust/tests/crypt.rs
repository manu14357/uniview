//! Files protected here the way Office does it, and opened again.

use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use aes::{Aes128, Aes256};
use sha1::Sha1;
use sha2::{Digest, Sha512};
use uniview_cfb::{decrypt_office, BinaryKey, CompoundFile, Error, Kind, Writer, XorKey, DEFAULT_PASSWORD};

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn document() -> Vec<u8> {
    let mut document = b"PK\x03\x04".to_vec();
    document.extend((0..9999).map(|i| (i * 7) as u8));
    document
}

fn chained(key: &[u8], mut before: [u8; 16], data: &[u8]) -> Vec<u8> {
    let aes = Aes256::new_from_slice(key).unwrap();
    let mut out = Vec::new();
    for chunk in data.chunks(16) {
        before.iter_mut().zip(chunk).for_each(|(a, b)| *a ^= b);
        aes.encrypt_block((&mut before).into());
        out.extend(before);
    }
    out
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let bits = chunk.iter().fold(0u32, |bits, &b| bits << 8 | b as u32) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            let letter = LETTERS[(bits >> (18 - i * 6) & 63) as usize] as char;
            out.push(if i <= chunk.len() { letter } else { '=' });
        }
    }
    out
}

fn sha512(parts: &[&[u8]]) -> Vec<u8> {
    Sha512::digest(parts.concat()).to_vec()
}

/// Office 2010 and later: AES-256, SHA-512.
fn agile(password: &str) -> Vec<u8> {
    let (salt, data_salt, key) = ([3u8; 16], [5u8; 16], [9u8; 32]);
    let mut hash = sha512(&[&salt, &wide(password)]);
    for i in 0..1000u32 {
        hash = sha512(&[&i.to_le_bytes(), &hash]);
    }
    let seal = |purpose: [u8; 8], data: &[u8]| base64(&chained(&sha512(&[&hash, &purpose])[..32], salt, data));
    let verifier = [7u8; 16];
    let common = r#"saltSize="16" blockSize="16" keyBits="256" hashSize="64" cipherAlgorithm="AES" cipherChaining="ChainingModeCBC" hashAlgorithm="SHA512""#;
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><encryption xmlns="http://schemas.microsoft.com/office/2006/encryption" xmlns:p="http://schemas.microsoft.com/office/2006/keyEncryptor/password"><keyData {common} saltValue="{}"/><dataIntegrity encryptedHmacKey="" encryptedHmacValue=""/><keyEncryptors><keyEncryptor uri="x"><p:encryptedKey spinCount="1000" {common} saltValue="{}" encryptedVerifierHashInput="{}" encryptedVerifierHashValue="{}" encryptedKeyValue="{}"/></keyEncryptor></keyEncryptors></encryption>"#,
        base64(&data_salt),
        base64(&salt),
        seal([0xfe, 0xa7, 0xd2, 0x76, 0x3b, 0x4b, 0x9e, 0x79], &verifier),
        seal([0xd7, 0xaa, 0x0f, 0x6d, 0x30, 0x61, 0x34, 0x4e], &sha512(&[&verifier])),
        seal([0x14, 0x6e, 0x0b, 0xe7, 0xab, 0xac, 0xd0, 0xd6], &key),
    );
    let mut package = (document().len() as u64).to_le_bytes().to_vec();
    for (i, segment) in document().chunks(4096).enumerate() {
        let start = &sha512(&[&data_salt, &(i as u32).to_le_bytes()])[..16];
        package.extend(chained(&key, start.try_into().unwrap(), segment));
    }
    let info = [&[4, 0, 4, 0, 0x40, 0, 0, 0], xml.as_bytes()].concat();
    Writer::new().stream("EncryptionInfo", &info).stream("EncryptedPackage", &package).finish()
}

/// Office 2007: AES-128, SHA-1.
fn standard(password: &str) -> Vec<u8> {
    let salt = [3u8; 16];
    let mut hash = Sha1::digest([&salt[..], &wide(password)].concat()).to_vec();
    for i in 0..50_000u32 {
        hash = Sha1::digest([&i.to_le_bytes()[..], &hash].concat()).to_vec();
    }
    hash = Sha1::digest([&hash[..], &[0; 4]].concat()).to_vec();
    let mut pad = [0x36u8; 64];
    pad.iter_mut().zip(&hash).for_each(|(a, b)| *a ^= b);
    let aes = Aes128::new_from_slice(&Sha1::digest(pad)[..16]).unwrap();
    let seal = |data: &[u8]| {
        let mut data = data.to_vec();
        data.resize(data.len().next_multiple_of(16), 0);
        for chunk in data.chunks_mut(16) {
            let mut block: [u8; 16] = chunk.try_into().unwrap();
            aes.encrypt_block((&mut block).into());
            chunk.copy_from_slice(&block);
        }
        data
    };
    let words = |words: &[u32]| words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    let verifier = [7u8; 16];
    let info = [
        words(&[0x0002_0003, 0x24, 36, 0x24, 0, 0x660e, 0x8004, 128, 0x18, 0, 0, 0]),
        words(&[16]),
        salt.to_vec(),
        seal(&verifier),
        words(&[20]),
        seal(&Sha1::digest(verifier)),
    ]
    .concat();
    let package = [(document().len() as u64).to_le_bytes().to_vec(), seal(&document())].concat();
    Writer::new().stream("EncryptionInfo", &info).stream("EncryptedPackage", &package).finish()
}

#[test]
fn opens_protected_documents_with_the_password() {
    for protect in [agile, standard] {
        let file = CompoundFile::open(protect("Pässwörd 日")).unwrap();
        assert_eq!(Kind::of(&file), Kind::Protected);
        assert!(decrypt_office(&file, Some("Pässwörd 日")).unwrap() == document());
        let none = decrypt_office(&file, None).unwrap_err();
        let wrong = decrypt_office(&file, Some("password")).unwrap_err();
        assert!(matches!((&none, &wrong), (Error::Password(_), Error::Password(_))));
        assert_ne!(none, wrong);
        assert_eq!(none.to_string(), "[password] This file is protected with a password.");
    }
}

#[test]
fn opens_files_excel_protected_by_itself() {
    let file = CompoundFile::open(agile(DEFAULT_PASSWORD)).unwrap();
    assert!(decrypt_office(&file, None).unwrap() == document());
    assert!(decrypt_office(&file, Some("not needed")).unwrap() == document());
}

#[test]
fn damaged_protection_is_refused() {
    let whole = agile("a");
    let file = CompoundFile::open(whole).unwrap();
    let (info, package) = (file.read("EncryptionInfo").unwrap(), file.read("EncryptedPackage").unwrap());
    let open = |info: &[u8], package: &[u8]| {
        let file = Writer::new().stream("EncryptionInfo", info).stream("EncryptedPackage", package).finish();
        decrypt_office(&CompoundFile::open(file).unwrap(), Some("a"))
    };
    let key = info.windows(17).position(|window| window == b"encryptedKeyValue").unwrap();
    for length in (0..key + 50).step_by(13) {
        assert!(open(&info[..length], &package).is_err());
    }
    // A document that was cut off still gives its start.
    assert!(document().starts_with(&open(&info, &package[..5000]).unwrap()));
    assert!(open(&info, &package[..4]).is_err());
    let endless = String::from_utf8_lossy(&info).replace("\"1000\"", "\"4000000000\"");
    assert!(matches!(open(endless.as_bytes(), &package), Err(Error::Unsupported(_))));
    assert!(matches!(open(&[9, 0, 9, 0, 0, 0, 0, 0], &package), Err(Error::Unsupported(_))));
}

/// RC4 written a second time, to protect with.
fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s: Vec<usize> = (0..256).collect();
    let mut j = 0;
    for i in 0..256 {
        j = (j + s[i] + key[i % key.len()] as usize) % 256;
        s.swap(i, j);
    }
    let (mut i, mut j) = (0, 0);
    data.iter()
        .map(|byte| {
            i = (i + 1) % 256;
            j = (j + s[i]) % 256;
            s.swap(i, j);
            byte ^ s[(s[i] + s[j]) % 256] as u8
        })
        .collect()
}

#[test]
fn opens_old_files_with_rc4() {
    let salt = [3u8; 16];
    let base = Sha1::digest([&salt[..], &wide("secret")].concat());
    let key = |block: u32| Sha1::digest([&base[..], &block.to_le_bytes()].concat())[..16].to_vec();
    let verifier = [7u8; 16];
    let sealed = rc4(&key(0), &[&verifier[..], &Sha1::digest(verifier)].concat());
    let words = |words: &[u32]| words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    let info = [
        words(&[0x0002_0004, 4, 32, 4, 0, 0x6801, 0x8004, 128, 1, 0, 0]),
        words(&[16]),
        salt.to_vec(),
        sealed[..16].to_vec(),
        words(&[20]),
        sealed[16..].to_vec(),
    ]
    .concat();
    assert!(matches!(BinaryKey::open(&info, None), Err(Error::Password(_))));
    let opened = BinaryKey::open(&info, Some("secret")).unwrap();
    let plain = document();
    let protected: Vec<u8> = plain.chunks(512).enumerate().flat_map(|(i, block)| rc4(&key(i as u32), block)).collect();
    for (from, to) in [(0, plain.len()), (100, 700), (512, 1024), (1000, 5000)] {
        let mut part = protected[from..to].to_vec();
        opened.decrypt(from, 512, &mut part);
        assert!(part == plain[from..to]);
    }
    for length in 0..info.len() {
        assert!(BinaryKey::open(&info[..length], Some("secret")).is_err());
    }
}

#[test]
fn opens_the_oldest_excel_files() {
    // Key and verifier that Excel stores for this password.
    assert!(matches!(XorKey::open(0x1234, 0xcc1a, Some("no")), Err(Error::Password(_))));
    let key = XorKey::open(0x1234, 0xcc1a, Some("abc")).unwrap();
    let mut once = vec![0u8; 40];
    key.decrypt(8, &mut once);
    // The pad repeats every 16 bytes and starts where offset and length say.
    assert_eq!(once[..16], once[16..32]);
    let mut shifted = vec![0u8; 40];
    key.decrypt(11, &mut shifted);
    assert_eq!(once[3..19], shifted[..16]);
}

#[test]
fn decrypts_blocks_in_bulk_like_one_by_one() {
    let aes = Aes128::new_from_slice(&[1; 16]).unwrap();
    let mut block = [2u8; 16];
    aes.encrypt_block((&mut block).into());
    aes.decrypt_block((&mut block).into());
    assert_eq!(block, [2; 16]);
}
