//! SSH/SFTP connectivity for `RemoteSource`.

pub mod config;
mod remote;

pub use remote::RemoteSource;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::source::SourceError;

/// One long-lived connection per host alias, reused across opens.
static CACHE: OnceLock<Mutex<HashMap<String, Arc<RemoteSource>>>> = OnceLock::new();

/// Get the cached connection for `alias`, connecting on first use.
pub fn get_or_connect(alias: &str) -> Result<Arc<RemoteSource>, SourceError> {
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));

    if let Some(src) = cache.lock().unwrap().get(alias) {
        return Ok(src.clone());
    }

    // Connect outside the lock (it blocks on the network), then cache it.
    let src = Arc::new(RemoteSource::connect(alias)?);
    let mut map = cache.lock().unwrap();
    Ok(map.entry(alias.to_string()).or_insert(src).clone())
}
