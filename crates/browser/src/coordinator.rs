use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use tokio::sync::{Mutex as TokioMutex, RwLock};

pub fn connected_browsers() -> &'static Arc<RwLock<HashSet<String>>> {
    static BROWSERS: OnceLock<Arc<RwLock<HashSet<String>>>> = OnceLock::new();
    BROWSERS.get_or_init(|| Arc::new(RwLock::new(HashSet::new())))
}

fn launcher_mutexes() -> &'static RwLock<HashMap<String, Arc<TokioMutex<()>>>> {
    static MUTEXES: OnceLock<RwLock<HashMap<String, Arc<TokioMutex<()>>>>> = OnceLock::new();
    MUTEXES.get_or_init(|| RwLock::new(HashMap::new()))
}

pub async fn get_browser_launcher_lock(browser_id: &str) -> Arc<TokioMutex<()>> {
    let mut map = launcher_mutexes().write().await;
    map.entry(browser_id.to_string())
        .or_insert_with(|| Arc::new(TokioMutex::new(())))
        .clone()
}
