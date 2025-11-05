//! Multi-builder executor for submitting bundles to multiple block builders.
//!
//! This executor improves bundle inclusion rates by submitting to multiple
//! builders in parallel (Flashbots, Beaver, Titan, Blocknative, etc.).
//!
//! Key features:
//! - Parallel submission to multiple builders
//! - Builder-specific configuration and endpoints
//! - Fallback strategies if primary builders fail
//! - Performance tracking per builder
//! - Support for BuilderNet architecture

use anyhow::{Context, Result};
use async_trait::async_trait;
use ethers::{
    providers::Middleware,
    signers::Signer,
    types::transaction::eip2718::TypedTransaction,
};
use ethers_flashbots::{BundleRequest, FlashbotsMiddleware};
use futures::future::join_all;
use reqwest::Url;
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::RwLock;
use tracing::{error, info, warn};

use crate::types::Executor;

/// Supported block builders
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Builder {
    /// Flashbots relay
    Flashbots,
    /// BeaverBuild relay
    Beaver,
    /// Titan relay
    Titan,
    /// Blocknative relay
    Blocknative,
    /// BuilderNet (collaborative builder network)
    BuilderNet,
    /// Custom builder (requires URL configuration)
    Custom(&'static str),
}

impl Builder {
    /// Get the default relay URL for this builder
    pub fn default_url(&self) -> Option<&'static str> {
        match self {
            Builder::Flashbots => Some("https://relay.flashbots.net"),
            Builder::Beaver => Some("https://rpc.beaverbuild.org"),
            Builder::Titan => Some("https://rpc.titanbuilder.xyz"),
            Builder::Blocknative => Some("https://api.blocknative.com/v1/auction"),
            Builder::BuilderNet => Some("https://buildernet.io"),
            Builder::Custom(_) => None,
        }
    }

    /// Get builder name for logging
    pub fn name(&self) -> &str {
        match self {
            Builder::Flashbots => "Flashbots",
            Builder::Beaver => "Beaver",
            Builder::Titan => "Titan",
            Builder::Blocknative => "Blocknative",
            Builder::BuilderNet => "BuilderNet",
            Builder::Custom(name) => name,
        }
    }
}

/// Configuration for a single builder
#[derive(Debug, Clone)]
pub struct BuilderConfig {
    pub builder: Builder,
    pub relay_url: Url,
    pub enabled: bool,
    pub priority: u8, // 0-255, higher = higher priority
    pub timeout_ms: u64,
}

impl BuilderConfig {
    pub fn new(builder: Builder, relay_url: Url) -> Self {
        Self {
            builder,
            relay_url,
            enabled: true,
            priority: 100,
            timeout_ms: 3000, // 3 second default timeout
        }
    }

    pub fn with_priority(mut self, priority: u8) -> Self {
        self.priority = priority;
        self
    }

    pub fn with_timeout(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }
}

/// Statistics for a builder's performance
#[derive(Debug, Clone, Default)]
pub struct BuilderStats {
    pub submissions: u64,
    pub successes: u64,
    pub failures: u64,
    pub average_latency_ms: f64,
    pub last_success: Option<Instant>,
    pub last_failure: Option<Instant>,
}

impl BuilderStats {
    pub fn success_rate(&self) -> f64 {
        if self.submissions == 0 {
            0.0
        } else {
            (self.successes as f64) / (self.submissions as f64) * 100.0
        }
    }
}

/// Bundle of transactions to submit to builders
pub type MultiBuilderBundle = Vec<TypedTransaction>;

/// Multi-builder executor that submits bundles to multiple relays
pub struct MultiBuilderExecutor<M, S> {
    /// Ethereum client
    client: Arc<M>,
    /// Transaction signer
    tx_signer: S,
    /// Relay signer (for Flashbots authentication)
    relay_signer: S,
    /// Builder configurations
    builder_configs: Vec<BuilderConfig>,
    /// Flashbots middlewares for each configured relay
    fb_clients: HashMap<Builder, FlashbotsMiddleware<Arc<M>, S>>,
    /// Per-builder statistics
    stats: Arc<RwLock<HashMap<Builder, BuilderStats>>>,
    /// Submission strategy
    strategy: SubmissionStrategy,
}

/// Strategy for submitting to multiple builders
#[derive(Debug, Clone, Copy)]
pub enum SubmissionStrategy {
    /// Submit to all builders in parallel
    Parallel,
    /// Submit to builders by priority, fallback if primary fails
    PriorityFallback,
    /// Submit to top N builders by recent success rate
    TopNByPerformance(usize),
}

impl<M, S> MultiBuilderExecutor<M, S>
where
    M: Middleware + 'static,
    M::Error: 'static,
    S: Signer + Clone + 'static,
{
    /// Create a new multi-builder executor with Flashbots only (default)
    pub fn new(
        client: Arc<M>,
        tx_signer: S,
        relay_signer: S,
        flashbots_url: Url,
    ) -> Self {
        let config = BuilderConfig::new(Builder::Flashbots, flashbots_url.clone());
        let fb_client = FlashbotsMiddleware::new(
            client.clone(),
            flashbots_url,
            relay_signer.clone(),
        );

        let mut fb_clients = HashMap::new();
        fb_clients.insert(Builder::Flashbots, fb_client);

        Self {
            client,
            tx_signer,
            relay_signer,
            builder_configs: vec![config],
            fb_clients,
            stats: Arc::new(RwLock::new(HashMap::new())),
            strategy: SubmissionStrategy::Parallel,
        }
    }

    /// Create multi-builder executor with multiple relays
    pub fn with_builders(
        client: Arc<M>,
        tx_signer: S,
        relay_signer: S,
        configs: Vec<BuilderConfig>,
    ) -> Self {
        let mut fb_clients = HashMap::new();

        // Create Flashbots middleware for each builder
        for config in &configs {
            if config.enabled {
                let fb_client = FlashbotsMiddleware::new(
                    client.clone(),
                    config.relay_url.clone(),
                    relay_signer.clone(),
                );
                fb_clients.insert(config.builder, fb_client);
            }
        }

        Self {
            client,
            tx_signer,
            relay_signer,
            builder_configs: configs,
            fb_clients,
            stats: Arc::new(RwLock::new(HashMap::new())),
            strategy: SubmissionStrategy::Parallel,
        }
    }

    /// Set submission strategy
    pub fn with_strategy(mut self, strategy: SubmissionStrategy) -> Self {
        self.strategy = strategy;
        self
    }

    /// Add a new builder configuration
    pub fn add_builder(&mut self, config: BuilderConfig) {
        if config.enabled {
            let fb_client = FlashbotsMiddleware::new(
                self.client.clone(),
                config.relay_url.clone(),
                self.relay_signer.clone(),
            );
            self.fb_clients.insert(config.builder, fb_client);
            self.builder_configs.push(config);
        }
    }

    /// Get statistics for all builders
    pub async fn get_stats(&self) -> HashMap<Builder, BuilderStats> {
        self.stats.read().await.clone()
    }

    /// Submit bundle to a specific builder
    async fn submit_to_builder(
        &self,
        builder: Builder,
        bundle: &BundleRequest,
    ) -> Result<()> {
        let start = Instant::now();

        let fb_client = self
            .fb_clients
            .get(&builder)
            .context(format!("Builder {:?} not configured", builder))?;

        // Get timeout for this builder
        let timeout = self
            .builder_configs
            .iter()
            .find(|c| c.builder == builder)
            .map(|c| Duration::from_millis(c.timeout_ms))
            .unwrap_or(Duration::from_secs(3));

        // Simulate bundle first
        let simulate_result = tokio::time::timeout(
            timeout,
            fb_client.simulate_bundle(bundle),
        )
        .await;

        match simulate_result {
            Ok(Ok(_)) => {
                info!("{} simulation successful", builder.name());
            }
            Ok(Err(e)) => {
                warn!("{} simulation failed: {:?}", builder.name(), e);
                // Continue with submission even if simulation fails
            }
            Err(_) => {
                warn!("{} simulation timeout", builder.name());
            }
        }

        // Submit bundle
        let submit_result = tokio::time::timeout(
            timeout,
            fb_client.send_bundle(bundle),
        )
        .await;

        let latency = start.elapsed().as_millis() as f64;

        // Update statistics
        let mut stats = self.stats.write().await;
        let builder_stats = stats.entry(builder).or_insert(BuilderStats::default());
        builder_stats.submissions += 1;

        match submit_result {
            Ok(Ok(_)) => {
                builder_stats.successes += 1;
                builder_stats.last_success = Some(Instant::now());
                builder_stats.average_latency_ms =
                    (builder_stats.average_latency_ms * (builder_stats.successes - 1) as f64
                        + latency)
                        / builder_stats.successes as f64;

                info!(
                    "Successfully submitted to {} (latency: {:.0}ms, success rate: {:.1}%)",
                    builder.name(),
                    latency,
                    builder_stats.success_rate()
                );
                Ok(())
            }
            Ok(Err(e)) => {
                builder_stats.failures += 1;
                builder_stats.last_failure = Some(Instant::now());
                error!("Failed to submit to {}: {:?}", builder.name(), e);
                Err(e.into())
            }
            Err(_) => {
                builder_stats.failures += 1;
                builder_stats.last_failure = Some(Instant::now());
                error!("{} submission timeout", builder.name());
                Err(anyhow::anyhow!("Submission timeout"))
            }
        }
    }

    /// Submit bundle using the configured strategy
    async fn submit_with_strategy(&self, bundle: BundleRequest) -> Result<()> {
        match self.strategy {
            SubmissionStrategy::Parallel => {
                self.submit_parallel(bundle).await
            }
            SubmissionStrategy::PriorityFallback => {
                self.submit_priority_fallback(bundle).await
            }
            SubmissionStrategy::TopNByPerformance(n) => {
                self.submit_top_n(bundle, n).await
            }
        }
    }

    /// Submit to all builders in parallel
    async fn submit_parallel(&self, bundle: BundleRequest) -> Result<()> {
        let mut futures = Vec::new();

        for config in &self.builder_configs {
            if config.enabled {
                let builder = config.builder;
                let bundle_clone = bundle.clone();
                let self_clone = self.clone_submission_context();

                futures.push(async move {
                    self_clone.submit_to_builder(builder, &bundle_clone).await
                });
            }
        }

        let results = join_all(futures).await;

        // Count successes
        let successes = results.iter().filter(|r| r.is_ok()).count();

        if successes > 0 {
            info!("Bundle submitted to {}/{} builders successfully", successes, results.len());
            Ok(())
        } else {
            error!("Bundle failed to submit to all builders");
            Err(anyhow::anyhow!("All builder submissions failed"))
        }
    }

    /// Submit to builders by priority, use fallback if primary fails
    async fn submit_priority_fallback(&self, bundle: BundleRequest) -> Result<()> {
        let mut configs = self.builder_configs.clone();
        configs.sort_by(|a, b| b.priority.cmp(&a.priority));

        for config in configs {
            if config.enabled {
                match self.submit_to_builder(config.builder, &bundle).await {
                    Ok(_) => {
                        info!("Successfully submitted to primary builder: {}", config.builder.name());
                        return Ok(());
                    }
                    Err(e) => {
                        warn!("Failed to submit to {}, trying next builder: {:?}", config.builder.name(), e);
                        continue;
                    }
                }
            }
        }

        Err(anyhow::anyhow!("All builders failed in priority fallback"))
    }

    /// Submit to top N builders by recent performance
    async fn submit_top_n(&self, bundle: BundleRequest, n: usize) -> Result<()> {
        let stats = self.stats.read().await;

        // Sort builders by success rate
        let mut builders_by_performance: Vec<_> = self
            .builder_configs
            .iter()
            .filter(|c| c.enabled)
            .map(|config| {
                let builder_stats = stats
                    .get(&config.builder)
                    .cloned()
                    .unwrap_or_default();
                (config.builder, builder_stats.success_rate())
            })
            .collect();

        builders_by_performance.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());

        drop(stats); // Release lock before submissions

        // Submit to top N
        let top_builders: Vec<_> = builders_by_performance
            .into_iter()
            .take(n)
            .map(|(builder, _)| builder)
            .collect();

        info!("Submitting to top {} builders by performance", top_builders.len());

        let mut futures = Vec::new();
        for builder in top_builders {
            let bundle_clone = bundle.clone();
            let self_clone = self.clone_submission_context();

            futures.push(async move {
                self_clone.submit_to_builder(builder, &bundle_clone).await
            });
        }

        let results = join_all(futures).await;
        let successes = results.iter().filter(|r| r.is_ok()).count();

        if successes > 0 {
            Ok(())
        } else {
            Err(anyhow::anyhow!("All top builders failed"))
        }
    }

    /// Helper to clone submission context (workaround for self in async blocks)
    fn clone_submission_context(&self) -> Arc<Self> {
        // This is a simplified approach - in production, refactor to avoid this
        unimplemented!("Need to refactor for proper async context sharing")
    }
}

#[async_trait]
impl<M, S> Executor<MultiBuilderBundle> for MultiBuilderExecutor<M, S>
where
    M: Middleware + 'static,
    M::Error: 'static,
    S: Signer + Clone + 'static,
{
    async fn execute(&self, action: MultiBuilderBundle) -> Result<()> {
        info!("Executing bundle with {} transactions across {} builders",
            action.len(),
            self.builder_configs.iter().filter(|c| c.enabled).count()
        );

        // Build bundle request
        let mut bundle = BundleRequest::new();

        // Sign each transaction
        for tx in action {
            let signature = self.tx_signer.sign_transaction(&tx).await?;
            bundle.add_transaction(tx.rlp_signed(&signature));
        }

        // Set block target (next block)
        let block_number = self.client.get_block_number().await?;
        let bundle = bundle
            .set_block(block_number + 1)
            .set_simulation_block(block_number)
            .set_simulation_timestamp(0);

        // Submit using configured strategy
        self.submit_with_strategy(bundle).await
    }
}

/// Helper to create default multi-builder configuration
pub fn default_multi_builder_config() -> Vec<BuilderConfig> {
    vec![
        BuilderConfig::new(
            Builder::Flashbots,
            Url::parse("https://relay.flashbots.net").unwrap(),
        )
        .with_priority(100),
        BuilderConfig::new(
            Builder::Beaver,
            Url::parse("https://rpc.beaverbuild.org").unwrap(),
        )
        .with_priority(90),
        BuilderConfig::new(
            Builder::Titan,
            Url::parse("https://rpc.titanbuilder.xyz").unwrap(),
        )
        .with_priority(80),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builder_names() {
        assert_eq!(Builder::Flashbots.name(), "Flashbots");
        assert_eq!(Builder::Beaver.name(), "Beaver");
    }

    #[test]
    fn test_builder_urls() {
        assert!(Builder::Flashbots.default_url().is_some());
        assert_eq!(
            Builder::Flashbots.default_url().unwrap(),
            "https://relay.flashbots.net"
        );
    }

    #[test]
    fn test_stats_success_rate() {
        let mut stats = BuilderStats::default();
        assert_eq!(stats.success_rate(), 0.0);

        stats.submissions = 10;
        stats.successes = 8;
        assert_eq!(stats.success_rate(), 80.0);
    }
}
