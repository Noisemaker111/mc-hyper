//! Validate the gameplay limits in the official 1.21.1 item report independently
//! of JSON formatting, key order and unrelated item components.
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use mchyper_ir::sha256::sha256;

/// Default limits keyed by registry name. Custom component patches are separate.
#[derive(Debug, Default)]
pub struct ItemLimits(BTreeMap<String, u32>);

impl ItemLimits {
    /// Legacy installations without a staged report retain the historical default.
    pub fn get(&self, name: &str) -> u32 {
        self.0.get(name).copied().unwrap_or(64)
    }

    /// Parse a pinned report. Reject partial or altered tables before accepting players.
    pub fn load(path: &Path) -> io::Result<Self> {
        Self::parse(&std::fs::read(path)?)
    }

    /// Check an in-memory report using the same digest as a staged report.
    pub fn parse(report: &[u8]) -> io::Result<Self> {
        let items: BTreeMap<String, serde_json::Value> = serde_json::from_slice(report)?;
        let mut limits = BTreeMap::new();
        let mut canonical = String::new();
        for (id, item) in items {
            let limit = item["components"]["minecraft:max_stack_size"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing stack limit"))?;
            canonical.push_str(&format!("{id} {limit}\n"));
            limits.insert(id, limit);
        }
        let hash = sha256(canonical.as_bytes())
            .map(|b| format!("{b:02x}"))
            .concat();
        if hash != "7ac80509662846768c22d5e2fb9ca7cb951f928ba0d123587187ea9289629a4d" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected 1.21.1 stack limits",
            ));
        }
        Ok(Self(limits))
    }
}
