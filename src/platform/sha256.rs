use std::fs::File;
use std::io::Read;
use std::path::Path;

use windows::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash,
    BCryptGetProperty, BCryptHashData, BCryptOpenAlgorithmProvider, BCRYPT_ALG_HANDLE,
    BCRYPT_HASH_HANDLE, BCRYPT_HASH_LENGTH, BCRYPT_OBJECT_LENGTH, BCRYPT_SHA256_ALGORITHM,
};

/// Computes the lowercase hex SHA-256 digest of a file using Windows CNG (`BCrypt`).
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut alg = BCRYPT_ALG_HANDLE::default();
    unsafe {
        BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_SHA256_ALGORITHM, None, Default::default())
    }
    .ok()
    .map_err(|e| format!("BCryptOpenAlgorithmProvider failed: {e}"))?;

    struct AlgGuard(BCRYPT_ALG_HANDLE);
    impl Drop for AlgGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = BCryptCloseAlgorithmProvider(self.0, 0);
            }
        }
    }
    let _alg_guard = AlgGuard(alg);

    let mut obj_len_bytes = [0u8; 4];
    let mut cb_result = 0u32;
    unsafe {
        BCryptGetProperty(
            alg.into(),
            BCRYPT_OBJECT_LENGTH,
            Some(&mut obj_len_bytes),
            &mut cb_result,
            0,
        )
    }
    .ok()
    .map_err(|e| format!("BCryptGetProperty(OBJECT_LENGTH) failed: {e}"))?;
    let obj_len = u32::from_le_bytes(obj_len_bytes) as usize;

    let mut hash_len_bytes = [0u8; 4];
    unsafe {
        BCryptGetProperty(
            alg.into(),
            BCRYPT_HASH_LENGTH,
            Some(&mut hash_len_bytes),
            &mut cb_result,
            0,
        )
    }
    .ok()
    .map_err(|e| format!("BCryptGetProperty(HASH_LENGTH) failed: {e}"))?;
    let hash_len = u32::from_le_bytes(hash_len_bytes) as usize;

    let mut hash_obj = vec![0u8; obj_len];
    let mut hash_handle = BCRYPT_HASH_HANDLE::default();
    unsafe { BCryptCreateHash(alg, &mut hash_handle, Some(&mut hash_obj), None, 0) }
        .ok()
        .map_err(|e| format!("BCryptCreateHash failed: {e}"))?;

    struct HashGuard(BCRYPT_HASH_HANDLE);
    impl Drop for HashGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = BCryptDestroyHash(self.0);
            }
        }
    }
    let _hash_guard = HashGuard(hash_handle);

    let mut file = File::open(path).map_err(|e| format!("Failed to open file for SHA-256: {e}"))?;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed to read file for SHA-256: {e}"))?;
        if n == 0 {
            break;
        }
        unsafe { BCryptHashData(hash_handle, &buf[..n], 0) }
            .ok()
            .map_err(|e| format!("BCryptHashData failed: {e}"))?;
    }

    let mut digest = vec![0u8; hash_len];
    unsafe { BCryptFinishHash(hash_handle, &mut digest, 0) }
        .ok()
        .map_err(|e| format!("BCryptFinishHash failed: {e}"))?;

    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn hashes_known_abc_vector() {
        let mut tmp = tempfile::NamedTempFile::new().unwrap();
        tmp.write_all(b"abc").unwrap();
        let digest = sha256_file(tmp.path()).unwrap();
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
