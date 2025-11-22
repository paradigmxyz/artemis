use alloy::primitives::Address;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyConfig {
    pub arb_contract: Address,
    pub whitelisted_pairs: HashSet<Address>,
}

impl StrategyConfig {
    pub fn from_file(path: &Path) -> anyhow::Result<Self> {
        let bytes = std::fs::read(path)?;
        Ok(toml::from_slice(&bytes)?)
    }
}
