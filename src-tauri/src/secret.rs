//! Keeping a small secret (an account's sign-in cookie) on this PC so that only the same
//! Windows user can read it back: Windows encrypts it with a key tied to the signed-in
//! user (DPAPI), so the file is useless if it is copied to another PC or another user.

/// Encrypts `plain`; the result can only be decrypted by the same Windows user on this PC.
pub(crate) fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    imp::protect(plain)
}

/// The reverse of `protect`.
pub(crate) fn unprotect(sealed: &[u8]) -> Result<Vec<u8>, String> {
    imp::unprotect(sealed)
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    /// Mixed into the key, so another program's DPAPI blob isn't accepted as Luna's.
    const ENTROPY: &[u8] = b"Luna account store v1";

    fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 }
    }

    /// Copies the data Windows allocated for `out` and frees it.
    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let data = if out.pbData.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec()
        };
        if !out.pbData.is_null() {
            LocalFree(out.pbData as *mut core::ffi::c_void);
        }
        data
    }

    pub fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        unsafe {
            let input = blob(plain);
            let entropy = blob(ENTROPY);
            let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
            let ok = CryptProtectData(
                &input,
                std::ptr::null(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            );
            if ok == 0 {
                return Err("Windows couldn't encrypt the account for storage".to_string());
            }
            Ok(take(out))
        }
    }

    pub fn unprotect(sealed: &[u8]) -> Result<Vec<u8>, String> {
        unsafe {
            let input = blob(sealed);
            let entropy = blob(ENTROPY);
            let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
            let ok = CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            );
            if ok == 0 {
                return Err("Windows couldn't decrypt the saved account (it was saved by another Windows user or on another PC)".to_string());
            }
            Ok(take(out))
        }
    }
}

/// Luna only ships for Windows; this keeps it building (and testable) elsewhere. It does NOT
/// protect anything.
#[cfg(not(windows))]
mod imp {
    pub fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.to_vec())
    }
    pub fn unprotect(sealed: &[u8]) -> Result<Vec<u8>, String> {
        Ok(sealed.to_vec())
    }
}
