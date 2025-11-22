use alloy::providers::WsConnect;
use anyhow::{Context, Result};
use artemis_core::executors::flashbots_executor::{FlashbotsExecutor, SubmitTxToFlashbots};

use alloy::{providers::ProviderBuilder, signers::local::PrivateKeySigner};

use triangular_arb::config::StrategyConfig;
use triangular_arb::strategy::TriangularArbitrageStrategy;
use triangular_arb::types::uniswap_v2_log_filter;
use triangular_arb::types::{Action, Event};

use artemis_core::collectors::log_collector::BlockLogCollector;
// use opensea_sudo_arb::types::{Action, Config, Event};
use tracing::{info, Level};

use std::path::Path;

use artemis_core::engine::Engine;
use artemis_core::types::{CollectorMap, ExecutorMap};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct ArtemisConfig {
    // The private key of the wallet to use for signing transactions.
    pub eth_private_key: String,
    // The private key of the wallet to use for signing Flashbots relay requests.
    pub relay_private_key: String,
    // The address of the Ethereum RPC node.
    pub rpc: String,
    // The URL of the Flashbots relay.
    pub flashbots_relay_url: String,
    // The percentage of profit to pay in gas.
    pub _bid_percentage: u64,
    // The API key for OpenSea.
    pub _opensea_api_key: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    // Set up tracing and parse args.
    tracing_subscriber::fmt()
        .with_max_level(Level::INFO) // Set the maximum level to record events
        .init(); // Initialize the global default subscriber

    let config_file = "artemis_config.json";
    let config =
        serde_json::from_str::<ArtemisConfig>(std::fs::read_to_string(config_file)?.as_str())?;

    // Set up alloy provider.
    let connect = WsConnect::new(&config.rpc);
    let provider = ProviderBuilder::default()
        .connect_ws(connect)
        .await
        .context("failed to create ws-provider")?;

    // Set up engine.
    let mut engine: Engine<Event, Action> = Engine::default();

    // Set up triangular arbitrage strategy.
    let strategy_config =
        StrategyConfig::from_file(Path::new("./configs/triangular_arbitrage.sepolia.toml"))?;
    tracing::info!("strategy_config: {strategy_config:?}");
    let triangular_arb_strategy = Box::new(
        TriangularArbitrageStrategy::new(provider.clone(), strategy_config.clone()).await?,
    );
    engine.add_strategy(triangular_arb_strategy);

    // Set up up block log collector.
    let filter = uniswap_v2_log_filter(strategy_config.whitelisted_pairs.into_iter());
    let block_log_collector = Box::new(BlockLogCollector::new(provider.clone(), filter));
    let block_log_collector = CollectorMap::new(block_log_collector, Event::BlockLogs);
    engine.add_collector(Box::new(block_log_collector));

    // Set up flashbots executor.
    let _eth_signer: PrivateKeySigner = config.eth_private_key.parse()?;
    let relay_signer: PrivateKeySigner = config.relay_private_key.parse()?;

    let fb_executor = Box::new(FlashbotsExecutor::new(
        provider.clone(),
        relay_signer,
        config.flashbots_relay_url,
    )?);

    let fb_executor = ExecutorMap::new(fb_executor, |action: Action| match action {
        Action::SubmitTxToFlashbots(tx) => Some(SubmitTxToFlashbots { tx }),
        _ => None,
    });
    engine.add_executor(Box::new(fb_executor));

    // Start engine.
    if let Ok(mut set) = engine.run().await {
        while let Some(res) = set.join_next().await {
            info!("res: {:?}", res);
        }
    }
    Ok(())
}
