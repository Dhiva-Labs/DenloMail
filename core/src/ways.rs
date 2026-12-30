//! The ways through other computers that are open now, shared by everything
//! that connects, so there is never a second tunnel to the same place.

use crate::account::Account;
use crate::error::Result;
use crate::proxy::{Proxy, Route, Way};
use crate::secrets::SecretStore;
use crate::store::Store;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

const PROXY: &str = "proxy";
/// Stands where an address would, for the app's own proxy.
pub(crate) const EVERYONE: &str = "every account";

#[derive(Clone)]
pub struct Ways {
    pub(crate) secrets: Arc<dyn SecretStore>,
    open: Arc<Mutex<HashMap<String, Route>>>,
}

impl Ways {
    pub(crate) fn new(secrets: Box<dyn SecretStore>) -> Self {
        Ways { secrets: secrets.into(), open: Arc::default() }
    }

    fn open(&self) -> MutexGuard<'_, HashMap<String, Route>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// How to reach things for this account, or for the app as a whole. `None`
    /// means directly, which is only said when no proxy is set.
    pub fn route(&self, store: &Store, account: Option<&Account>) -> Result<Option<Route>> {
        match account.map(|a| (&a.way, a)) {
            Some((Way::Direct, _)) => Ok(None),
            Some((Way::Own(proxy), account)) => self.through(key(&account.email), proxy).map(Some),
            _ => app_proxy(store)?.map(|proxy| self.through(EVERYONE.into(), &proxy)).transpose(),
        }
    }

    pub(crate) fn through(&self, whose: String, proxy: &Proxy) -> Result<Route> {
        // Held while opening, so two threads don't open two.
        let mut open = self.open();
        if let Some(route) = open.get(&whose) {
            return Ok(route.clone());
        }
        let mut proxy = proxy.clone();
        if proxy.password.is_empty() {
            proxy.password = self.secrets.get(&proxy_key(&whose))?.unwrap_or_default();
        }
        let route = Route::open(&proxy)?;
        open.insert(whose, route.clone());
        Ok(route)
    }

    pub(crate) fn insert(&self, whose: &str, route: Route) {
        self.open().insert(whose.into(), route);
    }

    pub(crate) fn forget(&self, whose: &str) {
        self.open().remove(whose);
    }

    pub(crate) fn clear(&self) {
        self.open().clear();
    }
}

/// The proxy for every account that has no way of its own.
pub(crate) fn app_proxy(store: &Store) -> Result<Option<Proxy>> {
    Ok(store.setting(PROXY)?.map(|text| serde_json::from_str(&text)).transpose()?)
}

pub(crate) fn key(email: &str) -> String {
    email.trim().to_lowercase()
}

/// Where a proxy's password is in the key store.
pub(crate) fn proxy_key(whose: &str) -> String {
    format!("proxy for {whose}")
}
