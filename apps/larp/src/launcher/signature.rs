//! The signature of a release, checked before an update is unpacked.
//!
//! A release carries `<zip name>.sig` beside its zip: ECDSA P-256 over the version tag and the zip's
//! SHA-256, made by `tools/release.mjs` with a private key that is on the publisher's PC and never on the
//! release server. The public half is built into the program, so a server or account that was taken over
//! can offer a file but cannot make this program install it. The tag is signed too: an older signed
//! release cannot be offered again as a newer one. The checking is Windows' own (CNG).

use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, bail};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_ALG_HANDLE, BCRYPT_ECCKEY_BLOB, BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALGORITHM,
    BCRYPT_ECDSA_PUBLIC_P256_MAGIC, BCRYPT_HASH_HANDLE, BCRYPT_KEY_HANDLE, BCRYPT_SHA256_ALGORITHM,
    BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptDestroyKey, BCryptFinishHash,
    BCryptHashData, BCryptImportKeyPair, BCryptOpenAlgorithmProvider, BCryptVerifySignature,
};

/// The keys a release may be signed with (X then Y, hex). More than one only to move to a new key.
pub const PUBLIC_KEYS: &[&str] = &["c7e8eeb3439b809938164211235aa5074acab4ee5110c1fa96b34218f547e99dbcf6c741312ef29f6362cd7f5db27106aa136124e0c90288e7f34d7e4b648ca5"];

struct Algorithm(BCRYPT_ALG_HANDLE);

impl Algorithm {
    fn open(name: windows_sys::core::PCWSTR) -> Result<Algorithm> {
        let mut handle: BCRYPT_ALG_HANDLE = std::ptr::null_mut();
        // SAFETY: a valid out pointer and one of the system's own algorithm names.
        let status = unsafe { BCryptOpenAlgorithmProvider(&mut handle, name, std::ptr::null(), 0) };
        if status != 0 {
            bail!("Windows' cryptography is not available (0x{status:08x})");
        }
        Ok(Algorithm(handle))
    }
}

impl Drop for Algorithm {
    fn drop(&mut self) {
        // SAFETY: opened by `open`, closed once.
        unsafe { BCryptCloseAlgorithmProvider(self.0, 0) };
    }
}

/// The SHA-256 of everything `from` gives.
pub fn sha256(mut from: impl Read) -> Result<[u8; 32]> {
    let algorithm = Algorithm::open(BCRYPT_SHA256_ALGORITHM)?;
    let mut hash: BCRYPT_HASH_HANDLE = std::ptr::null_mut();
    // SAFETY: the system allocates the hash object (null and 0), no secret.
    let status = unsafe { BCryptCreateHash(algorithm.0, &mut hash, std::ptr::null_mut(), 0, std::ptr::null(), 0, 0) };
    if status != 0 {
        bail!("SHA-256 not started (0x{status:08x})");
    }
    let mut buffer = vec![0u8; 1 << 16];
    let result = (|| {
        loop {
            let n = from.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            // SAFETY: `n` bytes of `buffer` were just read.
            if unsafe { BCryptHashData(hash, buffer.as_ptr(), n as u32, 0) } != 0 {
                bail!("SHA-256 failed");
            }
        }
        let mut out = [0u8; 32];
        // SAFETY: SHA-256 is 32 bytes.
        if unsafe { BCryptFinishHash(hash, out.as_mut_ptr(), 32, 0) } != 0 {
            bail!("SHA-256 failed");
        }
        Ok(out)
    })();
    // SAFETY: made above, destroyed once.
    unsafe { BCryptDestroyHash(hash) };
    result
}

fn hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.trim().as_bytes();
    if text.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (byte, pair) in out.iter_mut().zip(text.chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

/// The text that is signed.
pub fn message(tag: &str, zip_sha256: &[u8; 32]) -> String {
    let digest: String = zip_sha256.iter().map(|b| format!("{b:02x}")).collect();
    format!("vigilante-update\n{tag}\n{digest}\n")
}

/// Whether `signature` (r then s) is `key`'s over `digest`.
fn signed_by(key: &[u8; 64], digest: &[u8; 32], signature: &[u8; 64]) -> Result<bool> {
    let algorithm = Algorithm::open(BCRYPT_ECDSA_P256_ALGORITHM)?;
    let header = BCRYPT_ECCKEY_BLOB { dwMagic: BCRYPT_ECDSA_PUBLIC_P256_MAGIC, cbKey: 32 };
    let mut blob = Vec::with_capacity(72);
    blob.extend_from_slice(&header.dwMagic.to_le_bytes());
    blob.extend_from_slice(&header.cbKey.to_le_bytes());
    blob.extend_from_slice(key);
    let mut handle: BCRYPT_KEY_HANDLE = std::ptr::null_mut();
    // SAFETY: a public key blob of the length given.
    let status = unsafe {
        BCryptImportKeyPair(algorithm.0, std::ptr::null_mut(), BCRYPT_ECCPUBLIC_BLOB, &mut handle, blob.as_ptr(), blob.len() as u32, 0)
    };
    if status != 0 {
        bail!("the built-in key was not accepted (0x{status:08x})");
    }
    // SAFETY: the digest and signature have the lengths given; no padding for ECDSA.
    let status = unsafe { BCryptVerifySignature(handle, std::ptr::null(), digest.as_ptr(), 32, signature.as_ptr(), 64, 0) };
    // SAFETY: imported above, destroyed once.
    unsafe { BCryptDestroyKey(handle) };
    Ok(status == 0)
}

/// `Ok` only when `signature_text` (the `.sig` file) signs `tag` and the file at `zip` with one of `keys`.
pub fn verify(zip: &Path, tag: &str, signature_text: &str, keys: &[&str]) -> Result<()> {
    let signature: [u8; 64] = hex(signature_text).context("the signature file is not a signature")?;
    let file = std::fs::File::open(zip).context("the download cannot be read")?;
    let digest = sha256(message(tag, &sha256(file)?).as_bytes())?;
    for key in keys {
        let key: [u8; 64] = hex(key).context("a built-in key is malformed")?;
        if signed_by(&key, &digest, &signature)? {
            return Ok(());
        }
    }
    bail!("the signature does not match the download")
}

/// A key pair of the moment and a signer, for the tests of the updater.
#[cfg(test)]
pub(super) mod test_key {
    use super::*;
    use windows_sys::Win32::Security::Cryptography::{
        BCryptExportKey, BCryptFinalizeKeyPair, BCryptGenerateKeyPair, BCryptSignHash,
    };

    pub struct Pair {
        _algorithm: Algorithm,
        key: BCRYPT_KEY_HANDLE,
        pub public: String,
    }

    fn to_hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    impl Pair {
        pub fn new() -> Pair {
            let algorithm = Algorithm::open(BCRYPT_ECDSA_P256_ALGORITHM).unwrap();
            let mut key: BCRYPT_KEY_HANDLE = std::ptr::null_mut();
            let mut blob = [0u8; 72];
            let mut n = 0u32;
            // SAFETY: valid out pointers; the public blob of P-256 is 72 bytes.
            unsafe {
                assert_eq!(BCryptGenerateKeyPair(algorithm.0, &mut key, 256, 0), 0);
                assert_eq!(BCryptFinalizeKeyPair(key, 0), 0);
                assert_eq!(BCryptExportKey(key, std::ptr::null_mut(), BCRYPT_ECCPUBLIC_BLOB, blob.as_mut_ptr(), 72, &mut n, 0), 0);
            }
            Pair { _algorithm: algorithm, key, public: to_hex(&blob[8..]) }
        }

        /// The `.sig` text for `zip` released as `tag`.
        pub fn sign(&self, tag: &str, zip: &[u8]) -> String {
            let digest = sha256(message(tag, &sha256(zip).unwrap()).as_bytes()).unwrap();
            let mut out = [0u8; 64];
            let mut n = 0u32;
            // SAFETY: a 32 byte digest in, a 64 byte signature out.
            unsafe { assert_eq!(BCryptSignHash(self.key, std::ptr::null(), digest.as_ptr(), 32, out.as_mut_ptr(), 64, &mut n, 0), 0) };
            to_hex(&out) + "\n"
        }
    }

    impl Drop for Pair {
        fn drop(&mut self) {
            // SAFETY: generated above, destroyed once.
            unsafe { BCryptDestroyKey(self.key) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("vig-sig-{name}-{}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// Signed with Node's crypto, as `tools/release.mjs` signs, with a key made for this test.
    #[test]
    fn a_signature_made_by_the_release_tool_is_accepted() {
        const KEY: &str = "ad1b073bbe39f03f68476a3c62b37b74a31eb2a7c29a2d7c1dcad250ebddfe39cc82d63bb682ff3753280a725b57d1dbf815bc031366baa29edc3dcc6d453dfc";
        const SIG: &str = "ae8fd22e133100723f7e7117b3f360998b9fa56e7586d510eacee5283bd92f9a1d0fa90833ad4de42b70bd75782c96240e6d5b0cd1b9eefe8bcd56d5d297a0fd\n";
        let zip = file("node", b"vigilante test release");
        verify(&zip, "v9.9.9", SIG, &[KEY]).unwrap();
        assert!(verify(&zip, "v9.9.8", SIG, &[KEY]).is_err(), "another version");
        assert!(verify(&zip, "v9.9.9", SIG, PUBLIC_KEYS).is_err(), "another key");
        let _ = std::fs::remove_file(zip);
    }

    #[test]
    fn the_built_in_keys_are_keys_windows_accepts() {
        for key in PUBLIC_KEYS {
            let key: [u8; 64] = hex(key).unwrap();
            assert!(!signed_by(&key, &[1; 32], &[1; 64]).unwrap());
        }
    }

    /// The release step: `VIGILANTE_VERIFY_ZIP=<zip> VIGILANTE_VERIFY_TAG=v1.2.3` checks the zip and
    /// its `.sig` against the key built into the program.
    #[test]
    #[ignore]
    fn the_release_on_disk_is_signed_with_the_built_in_key() {
        let zip = std::path::PathBuf::from(std::env::var_os("VIGILANTE_VERIFY_ZIP").expect("VIGILANTE_VERIFY_ZIP"));
        let tag = std::env::var("VIGILANTE_VERIFY_TAG").expect("VIGILANTE_VERIFY_TAG");
        let mut sig = zip.clone().into_os_string();
        sig.push(".sig");
        verify(&zip, &tag, &std::fs::read_to_string(sig).unwrap(), PUBLIC_KEYS).unwrap();
    }
}
