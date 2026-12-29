//! Current Windows user's machine-local generic credentials. The profile holds
//! a random lookup key. The caller validates the mailbox and provider binding.

use zeroize::Zeroizing;

pub const AVAILABLE: bool = cfg!(windows);

#[cfg(windows)]
pub use windows::{get, new_key, put, remove};

#[cfg(not(windows))]
pub use unsupported::{get, new_key, put, remove};

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ptr;
    use windows_sys::Win32::{
        Foundation::{ERROR_NOT_FOUND, GetLastError},
        Security::{
            Credentials::{
                CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
                CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
            },
            Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
        },
    };
    use zeroize::Zeroize;

    const FAILED: &str = "Could not access Windows Credential Manager.";

    pub fn new_key() -> Result<String, String> {
        let mut bytes = [0u8; 16];
        // SAFETY: the system RNG flag requires a null algorithm and the output
        // is exactly the supplied size. The resulting identifier is public.
        let status = unsafe {
            BCryptGenRandom(
                ptr::null_mut(),
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status != 0 {
            return Err(FAILED.into());
        }
        Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
    }

    fn target(key: &str) -> Result<Vec<u16>, String> {
        if key.len() != 32
            || !key
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err("Invalid MailWiz sign-in reference.".into());
        }
        Ok(format!("MailWiz/SignIn/v1/{key}\0")
            .encode_utf16()
            .collect())
    }

    pub fn put(key: &str, data: &[u8]) -> Result<(), String> {
        let mut name = target(key)?;
        if data.is_empty() || data.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err("Sign-in data does not fit Windows Credential Manager.".into());
        }
        // The FFI requires a writable pointer. Clear this owned copy on both outcomes.
        let mut blob = Zeroizing::new(data.to_vec());
        let entry = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: name is NUL-terminated. Both buffers outlive this synchronous call.
        if unsafe { CredWriteW(&entry, 0) } == 0 {
            return Err(FAILED.into());
        }
        Ok(())
    }

    fn read(key: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        let name = target(key)?;
        let mut raw = ptr::null_mut();
        // SAFETY: name is NUL-terminated and the out parameter is writable.
        if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) } == 0 {
            // SAFETY: no intervening API calls after CredReadW failed.
            return if unsafe { GetLastError() } == ERROR_NOT_FOUND {
                Ok(None)
            } else {
                Err(FAILED.into())
            };
        }
        // SAFETY: on success CredReadW supplies one owned allocation, including
        // the blob of CredentialBlobSize bytes. Clear the blob even if the entry
        // fails the persistence check. Free the allocation before returning.
        unsafe {
            let entry = raw.as_ref().ok_or(FAILED)?;
            let bytes = entry.CredentialBlobSize as usize;
            let result = if bytes == 0 || entry.CredentialBlob.is_null() {
                Err(FAILED.into())
            } else {
                let blob = std::slice::from_raw_parts_mut(entry.CredentialBlob, bytes);
                let copy = if bytes <= CRED_MAX_CREDENTIAL_BLOB_SIZE as usize
                    && entry.Type == CRED_TYPE_GENERIC
                    && entry.Persist == CRED_PERSIST_LOCAL_MACHINE
                {
                    Ok(Some(Zeroizing::new(blob.to_vec())))
                } else {
                    Err(FAILED.into())
                };
                blob.zeroize();
                copy
            };
            CredFree(raw.cast());
            result
        }
    }

    pub fn get(key: &str) -> Result<Zeroizing<Vec<u8>>, String> {
        read(key)?.ok_or_else(|| "Saved sign-in is missing. Reconnect in Accounts.".into())
    }

    pub fn remove(key: &str) -> Result<(), String> {
        let name = target(key)?;
        // SAFETY: name points to a terminated, scoped target for the entire call.
        if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0
            // SAFETY: inspect the error immediately on failure.
            && unsafe { GetLastError() } != ERROR_NOT_FOUND
        {
            return Err("Could not remove the Windows sign-in. Try again.".into());
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn refuses_malformed_targets_and_invalid_sizes() {
            for key in [
                "",
                "a",
                &"A".repeat(32),
                &"a".repeat(33),
                &format!("{}\0", "b".repeat(31)),
                &"../.".repeat(8),
            ] {
                assert!(put(key, b"fixture").is_err());
                assert!(get(key).is_err());
                assert!(remove(key).is_err());
            }
            let key = new_key().unwrap();
            assert!(put(&key, &[]).is_err());
            assert!(put(&key, &[0; 2561]).is_err());
        }

        #[test]
        fn windows_synthetic_round_trip_and_idempotent_cleanup() {
            struct Cleanup(String);
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    let _ = remove(&self.0);
                }
            }

            let key = new_key().unwrap();
            assert!(read(&key).unwrap().is_none());
            let _cleanup = Cleanup(key.clone());
            let first = b"synthetic\0fixture\xff";
            put(&key, first).unwrap();
            assert!(get(&key).unwrap().as_slice() == first);
            put(&key, &[42; 2560]).unwrap();
            assert!(get(&key).unwrap().as_slice() == [42; 2560]);
            remove(&key).unwrap();
            assert!(read(&key).unwrap().is_none());
            assert!(get(&key).is_err());
            remove(&key).unwrap();
        }
    }
}

#[cfg(not(windows))]
mod unsupported {
    use super::*;
    const UNAVAILABLE: &str = "Saved sign-in requires Windows Credential Manager.";

    pub fn new_key() -> Result<String, String> {
        Err(UNAVAILABLE.into())
    }
    pub fn put(_: &str, _: &[u8]) -> Result<(), String> {
        Err(UNAVAILABLE.into())
    }
    pub fn get(_: &str) -> Result<Zeroizing<Vec<u8>>, String> {
        Err(UNAVAILABLE.into())
    }
    pub fn remove(_: &str) -> Result<(), String> {
        Err(UNAVAILABLE.into())
    }

    #[cfg(test)]
    #[test]
    fn fails_closed() {
        assert!(new_key().is_err());
        assert!(put("fixture", b"fixture").is_err());
        assert!(get("fixture").is_err());
        assert!(remove("fixture").is_err());
    }
}
