const DPAPI_PREFIX: &str = "dpapi:v1:";

const PREFIX: &str = "vault:v1:";
const UNAVAILABLE: &str = "CREDENTIAL_UNAVAILABLE: 无法使用系统凭据服务。请解锁凭据库后重试，未改用明文存储。";

pub fn is_reference(value: &str) -> bool {
    value.strip_prefix(PREFIX).is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub fn create(value: &str) -> Result<String, String> {
    use ring::rand::{SecureRandom, SystemRandom};
    if value.trim().is_empty() || value.contains(['\0', '\r', '\n']) { return Err("无效的模型密钥。".into()); }
    let mut bytes = [0u8; 16];
    SystemRandom::new().fill(&mut bytes).map_err(|_| UNAVAILABLE)?;
    let reference = format!("{PREFIX}{}", encode_hex(&bytes));
    platform::put(&reference, value)?;
    if get(&reference).as_deref() != Ok(value) {
        remove(&reference)?;
        return Err(UNAVAILABLE.into());
    }
    Ok(reference)
}

pub fn get(reference: &str) -> Result<String, String> {
    if !is_reference(reference) { return Err(UNAVAILABLE.into()); }
    platform::get(reference)
}

pub fn remove(reference: &str) -> Result<(), String> {
    if !is_reference(reference) { return Err(UNAVAILABLE.into()); }
    platform::remove(reference)
}

#[cfg(all(not(test), any(target_os = "linux", target_os = "windows", target_os = "macos")))]
mod platform {
    use super::UNAVAILABLE;
    use keyring::{Entry, Error};

    fn entry(reference: &str) -> Result<Entry, String> {
        Entry::new("com.yubei.lumina.model", reference).map_err(|_| UNAVAILABLE.to_owned())
    }

    pub fn put(reference: &str, value: &str) -> Result<(), String> {
        entry(reference)?.set_password(value).map_err(|_| UNAVAILABLE.to_owned())
    }

    pub fn get(reference: &str) -> Result<String, String> {
        entry(reference)?.get_password().map_err(|_| UNAVAILABLE.to_owned())
    }

    pub fn remove(reference: &str) -> Result<(), String> {
        match entry(reference)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(_) => Err(UNAVAILABLE.into()),
        }
    }
}

#[cfg(all(not(test), not(any(target_os = "linux", target_os = "windows", target_os = "macos"))))]
mod platform {
    use super::UNAVAILABLE;
    pub fn put(_: &str, _: &str) -> Result<(), String> { Err(UNAVAILABLE.into()) }
    pub fn get(_: &str) -> Result<String, String> { Err(UNAVAILABLE.into()) }
    pub fn remove(_: &str) -> Result<(), String> { Err(UNAVAILABLE.into()) }
}

// Tests never modify the signed-in user's credential store.
#[cfg(test)]
pub(crate) mod platform {
    use std::{cell::{RefCell, Cell}, collections::HashMap};
    use super::UNAVAILABLE;
    thread_local! {
        static VAULT: RefCell<HashMap<String,String>> = RefCell::new(HashMap::new());
        pub static LOCKED: Cell<bool> = const { Cell::new(false) };
    }
    pub fn count() -> usize { VAULT.with(|v| v.borrow().len()) }
    pub fn put(reference: &str, value: &str) -> Result<(), String> {
        if LOCKED.with(Cell::get) { return Err(UNAVAILABLE.into()); }
        VAULT.with(|v| v.borrow_mut().insert(reference.into(), value.into()));
        Ok(())
    }
    pub fn get(reference: &str) -> Result<String, String> {
        if LOCKED.with(Cell::get) { return Err(UNAVAILABLE.into()); }
        VAULT.with(|v| v.borrow().get(reference).cloned()).ok_or_else(|| UNAVAILABLE.to_string())
    }
    pub fn remove(reference: &str) -> Result<(), String> {
        if LOCKED.with(Cell::get) { return Err(UNAVAILABLE.into()); }
        VAULT.with(|v| v.borrow_mut().remove(reference));
        Ok(())
    }
}

// Only used when importing settings written before the system vault migration.
pub fn decode_legacy(value: &str) -> Result<String, String> {
    if value.starts_with(PREFIX) { return Err(UNAVAILABLE.into()); }
    let Some(encoded) = value.strip_prefix(DPAPI_PREFIX) else {
        return Ok(value.to_string());
    };

    #[cfg(target_os = "windows")]
    {
        let encrypted = decode_hex(encoded)?;
        let plain = windows_dpapi::unprotect(&encrypted)?;
        String::from_utf8(plain).map_err(|error| format!("解码受保护凭据失败: {error}"))
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = encoded;
        Err("该凭据由 Windows DPAPI 保护，无法在当前系统解密".to_string())
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

#[cfg(target_os = "windows")]
fn decode_hex(value: &str) -> Result<Vec<u8>, String> {
    if value.len() % 2 != 0 {
        return Err("受保护凭据的十六进制长度无效".to_string());
    }
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let high = decode_nibble(pair[0])?;
            let low = decode_nibble(pair[1])?;
            Ok((high << 4) | low)
        })
        .collect()
}

#[cfg(target_os = "windows")]
fn decode_nibble(value: u8) -> Result<u8, String> {
    match value {
        b'0'..=b'9' => Ok(value - b'0'),
        b'a'..=b'f' => Ok(value - b'a' + 10),
        b'A'..=b'F' => Ok(value - b'A' + 10),
        _ => Err("受保护凭据包含无效的十六进制字符".to_string()),
    }
}

#[cfg(target_os = "windows")]
mod windows_dpapi {
    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptUnprotectData(
            input: *const DataBlob,
            description: *mut *mut u16,
            entropy: *const DataBlob,
            reserved: *mut std::ffi::c_void,
            prompt: *mut std::ffi::c_void,
            flags: u32,
            output: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(memory: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    pub fn unprotect(value: &[u8]) -> Result<Vec<u8>, String> {
        let input = DataBlob {
            cb_data: value.len() as u32,
            pb_data: value.as_ptr() as *mut u8,
        };
        let mut output = DataBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let succeeded = unsafe {
                CryptUnprotectData(
                    &input,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
        };
        if succeeded == 0 || output.pb_data.is_null() {
            return Err("Windows DPAPI 凭据保护操作失败".to_string());
        }
        let result = unsafe {
            let slice = std::slice::from_raw_parts(output.pb_data, output.cb_data as usize);
            let result = slice.to_vec();
            LocalFree(output.pb_data as *mut std::ffi::c_void);
            result
        };
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_round_trip_is_opaque_and_removal_is_idempotent() {
        let reference = create("sk-test-secret").expect("store");
        assert!(is_reference(&reference));
        assert!(!reference.contains("sk-test-secret"));
        assert_eq!(get(&reference).unwrap(), "sk-test-secret");
        assert!(get("plain").is_err());
        assert!(decode_legacy(&reference).is_err());
        remove(&reference).unwrap();
        remove(&reference).unwrap();
        assert!(get(&reference).is_err());
    }
}
