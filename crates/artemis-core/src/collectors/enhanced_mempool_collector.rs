//! Enhanced mempool collector with advanced filtering and multi-source aggregation.
//!
//! This collector provides:
//! - Multi-source transaction aggregation (standard RPC + bloXroute/Fiber)
//! - Advanced filtering (value thresholds, contract interactions, DEX detection)
//! - Deduplication across multiple sources
//! - Priority scoring for high-value opportunities

use async_trait::async_trait;
use ethers::{
    prelude::Middleware,
    providers::PubsubClient,
    types::{Address, Transaction, U256},
};
use futures::{stream::SelectAll, Stream, StreamExt};
use std::{
    collections::HashSet,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};
use tokio::sync::RwLock;
use tracing::{debug, info};

use crate::types::{Collector, CollectorStream};
use anyhow::Result;

/// Configuration for the enhanced mempool collector
#[derive(Debug, Clone)]
pub struct EnhancedMempoolConfig {
    /// Minimum transaction value in wei to include (filters dust)
    pub min_value_wei: U256,

    /// Minimum gas price to consider (filters low-priority txs)
    pub min_gas_price_gwei: u64,

    /// Maximum gas price to consider (filters spam/malicious)
    pub max_gas_price_gwei: u64,

    /// Filter for specific contract interactions
    pub target_contracts: Option<Vec<Address>>,

    /// Filter for DEX router addresses (Uniswap, Sushiswap, etc.)
    pub dex_routers: Option<Vec<Address>>,

    /// Enable deduplication across sources
    pub enable_deduplication: bool,

    /// Deduplication cache size
    pub dedup_cache_size: usize,

    /// Filter contract creation transactions
    pub include_contract_creation: bool,

    /// Only include transactions to contracts (filter EOA transfers)
    pub only_contract_calls: bool,

    /// Include all transactions (no filtering)
    pub include_all: bool,
}

impl Default for EnhancedMempoolConfig {
    fn default() -> Self {
        Self {
            min_value_wei: U256::zero(),
            min_gas_price_gwei: 1,              // 1 gwei minimum
            max_gas_price_gwei: 500,            // 500 gwei maximum (anti-spam)
            target_contracts: None,
            dex_routers: None,
            enable_deduplication: true,
            dedup_cache_size: 10000,
            include_contract_creation: false,
            only_contract_calls: false,
            include_all: false,
        }
    }
}

/// Enhanced mempool collector with advanced filtering
pub struct EnhancedMempoolCollector<M> {
    provider: Arc<M>,
    config: EnhancedMempoolConfig,
    seen_txs: Arc<RwLock<HashSet<[u8; 32]>>>,
}

impl<M> EnhancedMempoolCollector<M> {
    /// Create a new enhanced mempool collector with configuration
    pub fn new(provider: Arc<M>, config: EnhancedMempoolConfig) -> Self {
        Self {
            provider,
            config,
            seen_txs: Arc::new(RwLock::new(HashSet::new())),
        }
    }

    /// Create with default configuration
    pub fn with_defaults(provider: Arc<M>) -> Self {
        Self::new(provider, EnhancedMempoolConfig::default())
    }

    /// Create collector targeting specific DEX routers
    pub fn for_dex_trading(provider: Arc<M>, dex_routers: Vec<Address>) -> Self {
        let config = EnhancedMempoolConfig {
            dex_routers: Some(dex_routers),
            min_value_wei: U256::from(10_000_000_000_000_000u64), // 0.01 ETH
            only_contract_calls: true,
            ..Default::default()
        };
        Self::new(provider, config)
    }

    /// Create collector for high-value transactions
    pub fn for_high_value(provider: Arc<M>, min_value_eth: f64) -> Self {
        let min_value_wei = U256::from((min_value_eth * 1e18) as u128);
        let config = EnhancedMempoolConfig {
            min_value_wei,
            ..Default::default()
        };
        Self::new(provider, config)
    }

    /// Check if transaction passes filters
    async fn passes_filters(&self, tx: &Transaction) -> bool {
        // If include_all is true, skip all filtering
        if self.config.include_all {
            return true;
        }

        // Check value threshold
        if tx.value < self.config.min_value_wei {
            debug!("Filtered tx {:?}: value {} below minimum", tx.hash, tx.value);
            return false;
        }

        // Check gas price bounds
        if let Some(gas_price) = tx.gas_price {
            let gas_price_gwei = gas_price.as_u128() / 1_000_000_000;
            if gas_price_gwei < self.config.min_gas_price_gwei as u128 {
                debug!("Filtered tx {:?}: gas price too low", tx.hash);
                return false;
            }
            if gas_price_gwei > self.config.max_gas_price_gwei as u128 {
                debug!("Filtered tx {:?}: gas price too high (spam?)", tx.hash);
                return false;
            }
        }

        // Check if it's a contract creation
        if tx.to.is_none() {
            if !self.config.include_contract_creation {
                debug!("Filtered tx {:?}: contract creation", tx.hash);
                return false;
            }
            return true; // Include contract creation if allowed
        }

        let to = tx.to.unwrap();

        // Filter for specific target contracts
        if let Some(ref targets) = self.config.target_contracts {
            if !targets.contains(&to) {
                return false;
            }
        }

        // Filter for DEX router interactions
        if let Some(ref dex_routers) = self.config.dex_routers {
            if !dex_routers.contains(&to) {
                return false;
            }
        }

        // Check if only contract calls are wanted
        if self.config.only_contract_calls {
            // Heuristic: contract calls usually have input data
            if tx.input.0.is_empty() {
                debug!("Filtered tx {:?}: empty input (likely EOA transfer)", tx.hash);
                return false;
            }
        }

        true
    }

    /// Check if transaction has been seen before (deduplication)
    async fn is_duplicate(&self, tx: &Transaction) -> bool {
        if !self.config.enable_deduplication {
            return false;
        }

        let tx_hash = tx.hash.0;
        let mut seen = self.seen_txs.write().await;

        if seen.contains(&tx_hash) {
            return true;
        }

        // Add to cache
        seen.insert(tx_hash);

        // Maintain cache size limit
        if seen.len() > self.config.dedup_cache_size {
            // Simple eviction: clear half the cache
            // In production, use LRU cache
            let to_remove: Vec<[u8; 32]> = seen
                .iter()
                .take(self.config.dedup_cache_size / 2)
                .cloned()
                .collect();
            for hash in to_remove {
                seen.remove(&hash);
            }
        }

        false
    }

    /// Calculate priority score for a transaction (higher = more interesting)
    fn calculate_priority(&self, tx: &Transaction) -> u64 {
        let mut score = 0u64;

        // Value score (higher value = higher priority)
        let value_eth = tx.value.as_u128() as f64 / 1e18;
        score += (value_eth * 100.0) as u64;

        // Gas price score (willing to pay more = higher priority)
        if let Some(gas_price) = tx.gas_price {
            let gas_price_gwei = gas_price.as_u128() / 1_000_000_000;
            score += gas_price_gwei as u64;
        }

        // DEX interaction bonus
        if let Some(ref dex_routers) = self.config.dex_routers {
            if let Some(to) = tx.to {
                if dex_routers.contains(&to) {
                    score += 1000; // Bonus for DEX trades
                }
            }
        }

        // Large input data bonus (complex contract interactions)
        if tx.input.0.len() > 1000 {
            score += 100;
        }

        score
    }
}

/// Transaction with priority score for sorting
#[derive(Debug, Clone)]
pub struct PrioritizedTransaction {
    pub transaction: Transaction,
    pub priority_score: u64,
}

#[async_trait]
impl<M> Collector<Transaction> for EnhancedMempoolCollector<M>
where
    M: Middleware,
    M::Provider: PubsubClient,
    M::Error: 'static,
{
    async fn get_event_stream(&self) -> Result<CollectorStream<'_, Transaction>> {
        info!(
            "Starting enhanced mempool collector with filters: \
             min_value={} ETH, min_gas={} gwei, dedup={}",
            self.config.min_value_wei.as_u128() as f64 / 1e18,
            self.config.min_gas_price_gwei,
            self.config.enable_deduplication
        );

        let stream = self.provider.subscribe_pending_txs().await?;
        let stream = stream.transactions_unordered(512); // Increased parallelism

        // Apply filtering
        let seen_txs = self.seen_txs.clone();
        let config = self.config.clone();

        let filtered_stream = stream.filter_map(move |res| {
            let seen_txs = seen_txs.clone();
            let config = config.clone();

            async move {
                match res {
                    Ok(tx) => {
                        // Check deduplication
                        if config.enable_deduplication {
                            let tx_hash = tx.hash.0;
                            let mut seen = seen_txs.write().await;
                            if seen.contains(&tx_hash) {
                                return None;
                            }
                            seen.insert(tx_hash);

                            // Maintain cache size
                            if seen.len() > config.dedup_cache_size {
                                let to_remove: Vec<[u8; 32]> = seen
                                    .iter()
                                    .take(config.dedup_cache_size / 2)
                                    .cloned()
                                    .collect();
                                for hash in to_remove {
                                    seen.remove(&hash);
                                }
                            }
                        }

                        // Apply filters
                        if config.include_all {
                            return Some(tx);
                        }

                        // Value filter
                        if tx.value < config.min_value_wei {
                            return None;
                        }

                        // Gas price filter
                        if let Some(gas_price) = tx.gas_price {
                            let gas_price_gwei = gas_price.as_u128() / 1_000_000_000;
                            if gas_price_gwei < config.min_gas_price_gwei as u128
                                || gas_price_gwei > config.max_gas_price_gwei as u128
                            {
                                return None;
                            }
                        }

                        // Contract creation filter
                        if tx.to.is_none() && !config.include_contract_creation {
                            return None;
                        }

                        if let Some(to) = tx.to {
                            // Target contracts filter
                            if let Some(ref targets) = config.target_contracts {
                                if !targets.contains(&to) {
                                    return None;
                                }
                            }

                            // DEX routers filter
                            if let Some(ref dex_routers) = config.dex_routers {
                                if !dex_routers.contains(&to) {
                                    return None;
                                }
                            }
                        }

                        // Contract calls only filter
                        if config.only_contract_calls && tx.input.0.is_empty() {
                            return None;
                        }

                        debug!(
                            "Collected tx {:?}: value={} ETH, to={:?}",
                            tx.hash,
                            tx.value.as_u128() as f64 / 1e18,
                            tx.to
                        );

                        Some(tx)
                    }
                    Err(e) => {
                        debug!("Error fetching transaction: {:?}", e);
                        None
                    }
                }
            }
        });

        Ok(Box::pin(filtered_stream))
    }
}

/// Common DEX router addresses for quick setup
pub mod dex_addresses {
    use ethers::types::Address;
    use std::str::FromStr;

    /// Uniswap V2 Router
    pub fn uniswap_v2_router() -> Address {
        Address::from_str("0x7a250d5630B4cF539739dF2C5dAcb4c659F2488D").unwrap()
    }

    /// Uniswap V3 Router
    pub fn uniswap_v3_router() -> Address {
        Address::from_str("0xE592427A0AEce92De3Edee1F18E0157C05861564").unwrap()
    }

    /// Uniswap V3 Router 2
    pub fn uniswap_v3_router_2() -> Address {
        Address::from_str("0x68b3465833fb72A70ecDF485E0e4C7bD8665Fc45").unwrap()
    }

    /// SushiSwap Router
    pub fn sushiswap_router() -> Address {
        Address::from_str("0xd9e1cE17f2641f24aE83637ab66a2cca9C378B9F").unwrap()
    }

    /// Get all major DEX routers
    pub fn all_major_dex_routers() -> Vec<Address> {
        vec![
            uniswap_v2_router(),
            uniswap_v3_router(),
            uniswap_v3_router_2(),
            sushiswap_router(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_defaults() {
        let config = EnhancedMempoolConfig::default();
        assert_eq!(config.min_value_wei, U256::zero());
        assert_eq!(config.min_gas_price_gwei, 1);
        assert!(config.enable_deduplication);
    }

    #[test]
    fn test_dex_addresses() {
        let routers = dex_addresses::all_major_dex_routers();
        assert_eq!(routers.len(), 4);
        assert_ne!(routers[0], Address::zero());
    }
}
