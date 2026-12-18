//! Validate the gameplay limits in the official 1.21.1 item report independently
//! of JSON formatting, key order and unrelated item components.
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use mchyper_ir::sha256::sha256;

/// Default limits keyed by registry name. Custom component patches are separate.
#[derive(Debug, Default)]
pub struct ItemLimits {
    limits: BTreeMap<String, u32>,
    remainders: BTreeMap<String, String>,
}

impl ItemLimits {
    /// Legacy installations without a staged report retain the historical default.
    pub fn get(&self, name: &str) -> u32 {
        self.limits.get(name).copied().unwrap_or(64)
    }

    /// Parse a pinned report. Reject partial or altered tables before accepting players.
    pub fn load(path: &Path) -> io::Result<Self> {
        let mut rules = Self::parse(&std::fs::read(path)?)?;
        let packaged = path.with_file_name("crafting-remainders-1.21.1.json");
        let source = if packaged.try_exists()? {
            packaged
        } else {
            mmt_layer::MmtRoot::discover(None)
                .map_err(|_| io::Error::other("missing MMT crafting remainders"))?
                .knowledge_dir()
                .join("crafting-remainders-1.21.1.json")
        };
        let data = std::fs::read(source)
            .map_err(|e| io::Error::other(format!("MMT crafting remainders: {e}")))?;
        rules.remainders = serde_json::from_slice(&data)?;
        if crate::sha256_hex(&serde_json::to_vec(&rules.remainders)?)
            != "db0452ceafc73ef59bed42c733e946c3870488f154e7653e1b382b0becb77c67"
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected crafting remainders",
            ));
        }
        Ok(rules)
    }

    /// The default Recipe.getRemainingItems contract. Special recipes may override it.
    pub fn remainder(&self, item: &str) -> Option<&str> {
        self.remainders.get(item).map(String::as_str)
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
        Ok(Self {
            limits,
            remainders: BTreeMap::new(),
        })
    }
}
