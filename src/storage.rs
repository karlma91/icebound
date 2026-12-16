use std::{
    io,
    path::{Path, PathBuf},
};

#[cfg(not(target_arch = "wasm32"))]
pub use std::fs::{create_dir_all, read_to_string, write};

#[cfg(not(target_arch = "wasm32"))]
pub fn files(directory: &Path) -> io::Result<Vec<PathBuf>> {
    match std::fs::read_dir(directory) {
        Ok(entries) => entries.map(|entry| entry.map(|e| e.path())).collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

#[cfg(target_arch = "wasm32")]
pub use browser::*;

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::*;
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn ice_now() -> f64;
        fn ice_read(path: *const u8, len: usize, list: bool) -> i32;
        fn ice_copy(dest: *mut u8, len: usize);
        fn ice_write(path: *const u8, len: usize, data: *const u8, size: usize) -> bool;
    }

    pub fn now_ms() -> u128 {
        unsafe { ice_now() as u128 }
    }
    pub fn create_dir_all(_: impl AsRef<Path>) -> io::Result<()> {
        Ok(())
    }

    fn read(path: &Path, list: bool) -> io::Result<String> {
        let key = path.as_os_str().as_encoded_bytes();
        // The JS adapter retains the requested UTF-8 bytes until this synchronous copy.
        let size = unsafe { ice_read(key.as_ptr(), key.len(), list) };
        if size < 0 {
            return Err(io::ErrorKind::NotFound.into());
        }
        let mut bytes = vec![0; size as usize];
        unsafe { ice_copy(bytes.as_mut_ptr(), bytes.len()) }
        String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
        read(path.as_ref(), false)
    }

    pub fn files(directory: &Path) -> io::Result<Vec<PathBuf>> {
        Ok(serde_json::from_str(&read(directory, true)?)?)
    }

    pub fn write(path: impl AsRef<Path>, data: impl AsRef<[u8]>) -> io::Result<()> {
        let key = path.as_ref().as_os_str().as_encoded_bytes();
        let value = data.as_ref();
        if unsafe { ice_write(key.as_ptr(), key.len(), value.as_ptr(), value.len()) } {
            Ok(())
        } else {
            Err(io::Error::other("Browser storage unavailable"))
        }
    }
}
