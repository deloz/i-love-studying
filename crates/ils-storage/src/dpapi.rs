//! Windows DPAPI encryption helper scoped to the current OS user profile.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};

use crate::error::StorageError;

pub(crate) fn protect(plaintext: &[u8]) -> Result<Vec<u8>, StorageError> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(plaintext.len())
            .map_err(|_| StorageError::Crypto("payload too large for DPAPI".to_string()))?,
        // Win32 CryptProtectData does not mutate `pDataIn`.
        pbData: plaintext.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: `input` points to valid `plaintext` bytes for the duration of the call,
    // and `output` is a valid mutable blob filled by DPAPI on success.
    let ok = unsafe {
        CryptProtectData(
            &raw const input,
            null(),
            null(),
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        )
    };
    if ok == 0 || output.pbData.is_null() {
        return Err(StorageError::Crypto(
            std::io::Error::last_os_error().to_string(),
        ));
    }
    // SAFETY: `output.pbData` was allocated by CryptProtectData with length `output.cbData`.
    let encrypted =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    // SAFETY: DPAPI outputs must be released via `LocalFree`.
    unsafe {
        LocalFree(output.pbData.cast());
    }
    Ok(encrypted)
}

pub(crate) fn unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, StorageError> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(ciphertext.len())
            .map_err(|_| StorageError::Crypto("ciphertext too large for DPAPI".to_string()))?,
        // Win32 CryptUnprotectData does not mutate `pDataIn`.
        pbData: ciphertext.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: `input` points to valid `ciphertext` bytes for the duration of the call,
    // and `output` is a valid mutable blob filled by DPAPI on success.
    let ok = unsafe {
        CryptUnprotectData(
            &raw const input,
            null_mut(),
            null(),
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        )
    };
    if ok == 0 || output.pbData.is_null() {
        return Err(StorageError::Crypto(
            std::io::Error::last_os_error().to_string(),
        ));
    }
    // SAFETY: `output.pbData` was allocated by CryptUnprotectData with length `output.cbData`.
    let decrypted =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    // SAFETY: DPAPI outputs must be released via `LocalFree`.
    unsafe {
        LocalFree(output.pbData.cast());
    }
    Ok(decrypted)
}
