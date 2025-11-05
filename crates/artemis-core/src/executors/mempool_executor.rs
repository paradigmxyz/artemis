use std::sync::Arc;

use crate::types::Executor;
use crate::utilities::gas_optimizer::{GasOptimizer, GasOptimizerConfig};
use anyhow::{Context, Result};
use async_trait::async_trait;
use ethers::{
    providers::Middleware,
    types::{transaction::eip2718::TypedTransaction, Eip1559TransactionRequest, U256},
};
use tracing::{info, warn};

/// An executor that sends transactions to the mempool.
pub struct MempoolExecutor<M> {
    client: Arc<M>,
    gas_optimizer: GasOptimizer,
    use_eip1559: bool,
}

/// Information about the gas bid for a transaction.
#[derive(Debug, Clone)]
pub struct GasBidInfo {
    /// Total profit expected from opportunity
    pub total_profit: U256,

    /// Percentage of bid profit to use for gas
    pub bid_percentage: u64,
}

#[derive(Debug, Clone)]
pub struct SubmitTxToMempool {
    pub tx: TypedTransaction,
    pub gas_bid_info: Option<GasBidInfo>,
}

impl<M: Middleware> MempoolExecutor<M> {
    /// Create a new mempool executor with default gas optimization
    pub fn new(client: Arc<M>) -> Self {
        Self {
            client,
            gas_optimizer: GasOptimizer::new(),
            use_eip1559: true, // Default to EIP-1559
        }
    }

    /// Create a new mempool executor with custom gas optimizer configuration
    pub fn with_config(client: Arc<M>, config: GasOptimizerConfig) -> Self {
        Self {
            client,
            gas_optimizer: GasOptimizer::with_config(config),
            use_eip1559: true,
        }
    }

    /// Set whether to use EIP-1559 transactions
    pub fn set_eip1559(&mut self, use_eip1559: bool) {
        self.use_eip1559 = use_eip1559;
    }
}

#[async_trait]
impl<M> Executor<SubmitTxToMempool> for MempoolExecutor<M>
where
    M: Middleware,
    M::Error: 'static,
{
    /// Send a transaction to the mempool with optimized gas pricing.
    async fn execute(&self, mut action: SubmitTxToMempool) -> Result<()> {
        let gas_usage = self
            .client
            .estimate_gas(&action.tx, None)
            .await
            .context("Error estimating gas usage")?;

        if let Some(gas_bid_info) = action.gas_bid_info {
            // Use gas optimizer for profitable opportunities
            if self.use_eip1559 {
                // Get current network conditions
                let current_gas_price = self
                    .client
                    .get_gas_price()
                    .await
                    .context("Error getting gas price")?;

                // Get latest block for base fee
                let latest_block = self
                    .client
                    .get_block(ethers::types::BlockNumber::Latest)
                    .await
                    .context("Error getting latest block")?
                    .context("Latest block not found")?;

                let current_base_fee = latest_block
                    .base_fee_per_gas
                    .unwrap_or(current_gas_price);

                // Estimate priority fee (use 2 gwei as default)
                let priority_fee = U256::from(2_000_000_000u64);

                // Calculate optimal strategy using gas optimizer
                let strategy = self.gas_optimizer.calculate_eip1559_strategy(
                    gas_bid_info.total_profit,
                    gas_usage,
                    current_base_fee,
                    priority_fee,
                );

                // Check profitability
                if !strategy.is_profitable {
                    warn!(
                        "Opportunity not profitable after gas costs. Gross: {} ETH, Net: {} ETH, Gas Cost: {} ETH",
                        gas_bid_info.total_profit.as_u128() as f64 / 1e18,
                        strategy.net_profit.as_u128() as f64 / 1e18,
                        strategy.total_gas_cost.as_u128() as f64 / 1e18
                    );
                    return Ok(()); // Skip unprofitable transactions
                }

                info!(
                    "Optimized gas strategy - Max Fee: {} gwei, Priority: {} gwei, Net Profit: {} ETH",
                    strategy.max_fee_per_gas.as_u128() / 1_000_000_000,
                    strategy.priority_fee.as_u128() / 1_000_000_000,
                    strategy.net_profit.as_u128() as f64 / 1e18
                );

                // Set EIP-1559 gas parameters
                action.tx.set_gas(strategy.gas_limit);

                // For EIP-1559, we need to convert to Eip1559TransactionRequest
                // This is a simplified approach - in production, handle transaction types properly
                if let Some(max_fee) = action.tx.gas_price() {
                    action.tx.set_gas_price(strategy.max_fee_per_gas);
                }
            } else {
                // Legacy transaction pricing
                let current_gas_price = self
                    .client
                    .get_gas_price()
                    .await
                    .context("Error getting gas price")?;

                let strategy = self.gas_optimizer.calculate_legacy_strategy(
                    gas_bid_info.total_profit,
                    gas_usage,
                    current_gas_price,
                );

                if !strategy.is_profitable {
                    warn!(
                        "Opportunity not profitable after gas costs. Gross: {} ETH, Net: {} ETH",
                        gas_bid_info.total_profit.as_u128() as f64 / 1e18,
                        strategy.net_profit.as_u128() as f64 / 1e18
                    );
                    return Ok(());
                }

                info!(
                    "Legacy gas strategy - Gas Price: {} gwei, Net Profit: {} ETH",
                    strategy.base_fee.as_u128() / 1_000_000_000,
                    strategy.net_profit.as_u128() as f64 / 1e18
                );

                action.tx.set_gas_price(strategy.base_fee);
            }
        } else {
            // No profit info provided, use current gas price
            let gas_price = self
                .client
                .get_gas_price()
                .await
                .context("Error getting gas price")?;
            action.tx.set_gas_price(gas_price);
        }

        // Submit transaction
        let pending_tx = self.client.send_transaction(action.tx, None).await?;
        info!("Transaction submitted: {:?}", pending_tx.tx_hash());

        Ok(())
    }
}
