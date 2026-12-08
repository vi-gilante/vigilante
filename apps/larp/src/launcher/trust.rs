//! Is a program signed by Microsoft? Windows' own check of the signature, then
//! the chain must end at a Microsoft root and the signer must be Microsoft
//! Corporation. Used before a downloaded installer is run.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Security::Cryptography::{
    CERT_CHAIN_POLICY_MICROSOFT_ROOT, CERT_CHAIN_POLICY_PARA, CERT_CHAIN_POLICY_STATUS, CERT_NAME_ATTR_TYPE, CertGetNameStringW, CertVerifyCertificateChainPolicy,
};
use windows_sys::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
};

/// The organisation name's identifier in a certificate's subject.
const ORGANIZATION: &[u8] = b"2.5.4.10\0";

pub fn signed_by_microsoft(path: &Path) -> bool {
    let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: the structures live through the calls; what the provider hands back is read only
    // between VERIFY and CLOSE.
    unsafe {
        let mut file: WINTRUST_FILE_INFO = std::mem::zeroed();
        file.cbStruct = size_of::<WINTRUST_FILE_INFO>() as u32;
        file.pcwszFilePath = name.as_ptr();
        let mut data: WINTRUST_DATA = std::mem::zeroed();
        data.cbStruct = size_of::<WINTRUST_DATA>() as u32;
        data.dwUIChoice = WTD_UI_NONE;
        data.fdwRevocationChecks = WTD_REVOKE_NONE;
        data.dwUnionChoice = WTD_CHOICE_FILE;
        data.Anonymous.pFile = &mut file;
        data.dwStateAction = WTD_STATEACTION_VERIFY;
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let verified = WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast()) == 0;
        let good = verified && microsoft_signer(&data);
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast());
        good
    }
}

/// # Safety
/// `data` holds the state of a successful verification.
unsafe fn microsoft_signer(data: &WINTRUST_DATA) -> bool {
    // SAFETY: pointers from the trust provider, each checked before it is followed.
    unsafe {
        let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
        if provider.is_null() {
            return false;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
        if signer.is_null() || (*signer).pChainContext.is_null() {
            return false;
        }
        let chain = (*signer).pChainContext;
        let mut para: CERT_CHAIN_POLICY_PARA = std::mem::zeroed();
        para.cbSize = size_of::<CERT_CHAIN_POLICY_PARA>() as u32;
        let mut status: CERT_CHAIN_POLICY_STATUS = std::mem::zeroed();
        status.cbSize = size_of::<CERT_CHAIN_POLICY_STATUS>() as u32;
        // 0x20000: the Microsoft root of 2011, which signs applications, counts too.
        para.dwFlags = 0x0002_0000;
        if CertVerifyCertificateChainPolicy(CERT_CHAIN_POLICY_MICROSOFT_ROOT, chain, &para, &mut status) == 0 || status.dwError != 0 {
            return false;
        }
        if (*chain).cChain == 0 || (**(*chain).rgpChain).cElement == 0 {
            return false;
        }
        let leaf = (**(**(*chain).rgpChain).rgpElement).pCertContext;
        let mut name = [0u16; 128];
        let n = CertGetNameStringW(leaf, CERT_NAME_ATTR_TYPE, 0, ORGANIZATION.as_ptr().cast_mut().cast(), name.as_mut_ptr(), name.len() as u32) as usize;
        n > 1 && String::from_utf16_lossy(&name[..n - 1]) == "Microsoft Corporation"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This program is not signed; Windows' own system files carry a catalogue signature only.
    #[test]
    fn an_unsigned_or_missing_file_is_not_trusted() {
        assert!(!signed_by_microsoft(&std::env::current_exe().unwrap()));
        assert!(!signed_by_microsoft(Path::new("C:\\no-such-file.exe")));
    }

    /// Reads (never runs) a signed installer: `VIGILANTE_TEST_SIGNED=<file> cargo test -- --ignored`.
    #[test]
    #[ignore = "needs a Microsoft-signed file"]
    fn microsofts_installer_is_trusted_until_changed() {
        let file = std::path::PathBuf::from(std::env::var_os("VIGILANTE_TEST_SIGNED").unwrap());
        assert!(signed_by_microsoft(&file));
        let mut bytes = std::fs::read(&file).unwrap();
        let at = bytes.len() / 2;
        bytes[at] ^= 1;
        let copy = std::env::temp_dir().join(format!("vig-changed-{}.exe", std::process::id()));
        std::fs::write(&copy, bytes).unwrap();
        let trusted = signed_by_microsoft(&copy);
        let _ = std::fs::remove_file(&copy);
        assert!(!trusted);
    }
}
