//! Exclusive Resource Lease Registry (`workspace:<path>`, `gui:desktop`).
//!
//! Prevents concurrent Agents / Bots from mutating the same workspace directory or desktop GUI
//! simultaneously. Supports TTL auto-expiry and RAII `LeaseGuard` release on Drop.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::events::now_ms;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaseEntry {
    pub lease_id: String,
    pub resource: String,
    pub holder_id: String,
    pub reason: String,
    pub acquired_at: u64,
    pub expires_at: u64,
}

#[derive(Clone, Default)]
pub struct WorkspaceLeaseRegistry {
    leases: Arc<Mutex<HashMap<String, LeaseEntry>>>,
}

pub struct LeaseGuard {
    registry: WorkspaceLeaseRegistry,
    resource: String,
    lease_id: String,
}

impl LeaseGuard {
    pub fn lease_id(&self) -> &str {
        &self.lease_id
    }

    pub fn resource(&self) -> &str {
        &self.resource
    }
}

impl Drop for LeaseGuard {
    fn drop(&mut self) {
        self.registry.release(&self.resource, &self.lease_id);
    }
}

impl WorkspaceLeaseRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn canonical_workspace_resource(path: &std::path::Path) -> String {
        let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let raw = canon.to_string_lossy().replace('\\', "/");
        #[cfg(windows)]
        let norm = raw.to_ascii_lowercase();
        #[cfg(not(windows))]
        let norm = raw;
        format!("workspace:{}", norm.trim_end_matches('/'))
    }

    fn prune_expired(map: &mut HashMap<String, LeaseEntry>, now: u64) {
        map.retain(|_, v| v.expires_at > now);
    }

    /// Tries to acquire an exclusive lease immediately. Returns `Err(holder_id)` if currently held
    /// by a different owner. Re-entering with the exact same `holder_id` renews the lease.
    pub fn try_acquire(
        &self,
        resource: &str,
        holder_id: &str,
        reason: &str,
        ttl: Duration,
    ) -> Result<LeaseGuard, String> {
        let now = now_ms();
        let ttl_ms = (ttl.as_millis() as u64).clamp(500, 300_000);
        let mut map = self
            .leases
            .lock()
            .map_err(|_| "lease registry lock poisoned".to_string())?;
        Self::prune_expired(&mut map, now);

        if let Some(existing) = map.get(resource) {
            if existing.holder_id != holder_id {
                return Err(format!(
                    "RESOURCE_LEASE_HELD: `{resource}` is currently held by `{}` ({})",
                    existing.holder_id, existing.reason
                ));
            }
        }

        let lease_id = format!("lse_{}", &Uuid::new_v4().simple().to_string()[..12]);
        map.insert(
            resource.to_string(),
            LeaseEntry {
                lease_id: lease_id.clone(),
                resource: resource.to_string(),
                holder_id: holder_id.to_string(),
                reason: reason.to_string(),
                acquired_at: now,
                expires_at: now.saturating_add(ttl_ms),
            },
        );

        Ok(LeaseGuard {
            registry: self.clone(),
            resource: resource.to_string(),
            lease_id,
        })
    }

    /// Acquires an exclusive lease, polling briefly up to `wait_timeout` if currently contended.
    pub async fn acquire_wait(
        &self,
        resource: &str,
        holder_id: &str,
        reason: &str,
        ttl: Duration,
        wait_timeout: Duration,
    ) -> Result<LeaseGuard, String> {
        let deadline = tokio::time::Instant::now() + wait_timeout;
        loop {
            match self.try_acquire(resource, holder_id, reason, ttl) {
                Ok(guard) => return Ok(guard),
                Err(err) => {
                    if tokio::time::Instant::now() >= deadline {
                        return Err(err);
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            }
        }
    }

    pub fn release(&self, resource: &str, lease_id: &str) -> bool {
        let Ok(mut map) = self.leases.lock() else {
            return false;
        };
        if map.get(resource).is_some_and(|e| e.lease_id == lease_id) {
            map.remove(resource);
            return true;
        }
        false
    }

    pub fn list_active(&self) -> Vec<LeaseEntry> {
        let Ok(mut map) = self.leases.lock() else {
            return Vec::new();
        };
        Self::prune_expired(&mut map, now_ms());
        map.values().cloned().collect()
    }
}
