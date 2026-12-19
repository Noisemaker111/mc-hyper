//! NeoForge 21.1.268 network surface, resolved from the same MMT knowledge as Horizon.
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io;

/// A loader channel is unique within its protocol phase.
#[derive(Deserialize, Debug, Clone)]
pub struct Channel {
    pub id: String,
    pub version: String,
    pub flow: Option<i32>,
    pub optional: bool,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Network {
    pub minecraft: String,
    pub protocol: i32,
    pub loader: String,
    pub channels: BTreeMap<i32, Vec<Channel>>,
    #[serde(skip)]
    pub digest: String,
}

impl Network {
    pub fn load() -> io::Result<Self> {
        let root = mmt_layer::MmtRoot::discover(None).map_err(io::Error::other)?;
        let input = std::fs::read(root.knowledge_dir().join("neoforge-network-1.21.1.json"))?;
        let mut rules: Self = serde_json::from_slice(&input)?;
        if rules.protocol != 767 || rules.minecraft != "1.21.1" || rules.loader != "neoforge" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "wrong NeoForge network contract",
            ));
        }
        rules.digest = crate::sha256_hex(&input);
        Ok(rules)
    }

    pub fn validate(
        &self,
        phase: i32,
        id: &str,
        version: &str,
        flow: Option<i32>,
    ) -> Result<(), &'static str> {
        let local = self
            .channels
            .get(&phase)
            .and_then(|set| set.iter().find(|c| c.id == id))
            .ok_or("missing.client.server")?;
        if local.version != version {
            return Err("version.mismatch");
        }
        if local.flow != flow {
            return Err("flow.client.mismatch");
        }
        Ok(())
    }
}
