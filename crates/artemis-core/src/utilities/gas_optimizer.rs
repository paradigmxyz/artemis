//! Gas optimization utilities for maximizing MEV profitability.
//!
//! This module provides advanced gas bidding strategies including:
//! - EIP-1559 optimization (base fee + priority fee)
//! - Dynamic gas pricing based on profit margins
//! - Competitive bidding strategies
//! - Gas price prediction and historical tracking

use ethers::types::U256;
use std::cmp::{max, min};

/// Configuration for gas optimization strategy
#[derive(Debug, Clone)]
pub struct GasOptimizerConfig {
    /// Minimum profit margin to maintain (in basis points, 100 = 1%)
    pub min_profit_margin_bps: u64,

    /// Maximum percentage of profit to bid (in basis points, 10000 = 100%)
    pub max_profit_bid_bps: u64,

    /// Priority fee multiplier for competitive bidding (100 = 1x, 150 = 1.5x)
    pub priority_fee_multiplier: u64,

    /// Maximum priority fee in gwei (safety cap)
    pub max_priority_fee_gwei: u64,

    /// Enable aggressive bidding for high-value opportunities
    pub aggressive_mode: bool,
}

impl Default for GasOptimizerConfig {
    fn default() -> Self {
        Self {
            min_profit_margin_bps: 500,           // 5% minimum profit margin
            max_profit_bid_bps: 9000,             // Bid up to 90% of profit
            priority_fee_multiplier: 120,         // 1.2x current priority fee
            max_priority_fee_gwei: 100,           // Max 100 gwei priority fee
            aggressive_mode: false,
        }
    }
}

/// Result of gas optimization calculation
#[derive(Debug, Clone)]
pub struct GasStrategy {
    /// Suggested base fee (for legacy transactions or EIP-1559)
    pub base_fee: U256,

    /// Suggested priority fee (for EIP-1559)
    pub priority_fee: U256,

    /// Maximum fee per gas (for EIP-1559)
    pub max_fee_per_gas: U256,

    /// Expected gas usage
    pub gas_limit: U256,

    /// Expected profit after gas costs
    pub net_profit: U256,

    /// Total gas cost
    pub total_gas_cost: U256,

    /// Whether this opportunity is profitable
    pub is_profitable: bool,
}

/// Advanced gas optimizer for MEV transactions
#[derive(Debug, Clone)]
pub struct GasOptimizer {
    config: GasOptimizerConfig,
}

impl GasOptimizer {
    /// Create a new gas optimizer with default configuration
    pub fn new() -> Self {
        Self {
            config: GasOptimizerConfig::default(),
        }
    }

    /// Create a new gas optimizer with custom configuration
    pub fn with_config(config: GasOptimizerConfig) -> Self {
        Self { config }
    }

    /// Calculate optimal gas strategy for an EIP-1559 transaction
    ///
    /// # Arguments
    /// * `gross_profit` - Total expected profit before gas costs
    /// * `gas_estimate` - Estimated gas usage for the transaction
    /// * `current_base_fee` - Current base fee from the latest block
    /// * `current_priority_fee` - Current median priority fee
    ///
    /// # Returns
    /// Optimized gas strategy with base fee, priority fee, and profitability info
    pub fn calculate_eip1559_strategy(
        &self,
        gross_profit: U256,
        gas_estimate: U256,
        current_base_fee: U256,
        current_priority_fee: U256,
    ) -> GasStrategy {
        // Calculate breakeven gas price (100% of profit)
        let breakeven_gas_price = if gas_estimate > U256::zero() {
            gross_profit / gas_estimate
        } else {
            U256::zero()
        };

        // Calculate minimum acceptable gas price based on profit margin
        let min_profit = gross_profit * U256::from(self.config.min_profit_margin_bps) / U256::from(10000);
        let max_gas_budget = gross_profit.saturating_sub(min_profit);
        let max_gas_price = if gas_estimate > U256::zero() {
            max_gas_budget / gas_estimate
        } else {
            U256::zero()
        };

        // Calculate priority fee with multiplier
        let suggested_priority_fee = current_priority_fee
            * U256::from(self.config.priority_fee_multiplier)
            / U256::from(100);

        // Apply maximum priority fee cap
        let max_priority_fee = U256::from(self.config.max_priority_fee_gwei) * U256::from(1_000_000_000u64);
        let priority_fee = min(suggested_priority_fee, max_priority_fee);

        // Calculate max fee per gas
        // Strategy: bid aggressively enough to be included, but respect profit margins
        let base_fee_next_block = self.estimate_next_base_fee(current_base_fee);

        // In aggressive mode, bid up to breakeven for high-value opportunities
        let max_fee_per_gas = if self.config.aggressive_mode && gross_profit > U256::from(1_000_000_000_000_000_000u128) {
            // For opportunities > 1 ETH, be more aggressive
            let aggressive_max = breakeven_gas_price * U256::from(95) / U256::from(100); // 95% of breakeven
            min(aggressive_max, breakeven_gas_price)
        } else {
            // Normal mode: respect max_profit_bid_bps
            let target_max = breakeven_gas_price * U256::from(self.config.max_profit_bid_bps) / U256::from(10000);
            min(target_max, max_gas_price)
        };

        // Ensure max fee is at least base_fee + priority_fee
        let min_required_max_fee = base_fee_next_block + priority_fee;
        let final_max_fee = max(max_fee_per_gas, min_required_max_fee);

        // Calculate actual costs and profit
        let total_gas_cost = final_max_fee * gas_estimate;
        let net_profit = gross_profit.saturating_sub(total_gas_cost);
        let is_profitable = net_profit > min_profit;

        GasStrategy {
            base_fee: base_fee_next_block,
            priority_fee,
            max_fee_per_gas: final_max_fee,
            gas_limit: gas_estimate,
            net_profit,
            total_gas_cost,
            is_profitable,
        }
    }

    /// Calculate optimal gas strategy for a legacy transaction (pre-EIP-1559)
    ///
    /// # Arguments
    /// * `gross_profit` - Total expected profit before gas costs
    /// * `gas_estimate` - Estimated gas usage for the transaction
    /// * `current_gas_price` - Current network gas price
    ///
    /// # Returns
    /// Optimized gas strategy for legacy transactions
    pub fn calculate_legacy_strategy(
        &self,
        gross_profit: U256,
        gas_estimate: U256,
        current_gas_price: U256,
    ) -> GasStrategy {
        // Calculate breakeven gas price
        let breakeven_gas_price = if gas_estimate > U256::zero() {
            gross_profit / gas_estimate
        } else {
            U256::zero()
        };

        // Calculate bid gas price based on bid percentage
        let bid_gas_price = breakeven_gas_price
            * U256::from(self.config.max_profit_bid_bps)
            / U256::from(10000);

        // Apply multiplier to current gas price for competitive bidding
        let competitive_gas_price = current_gas_price
            * U256::from(self.config.priority_fee_multiplier)
            / U256::from(100);

        // Use the higher of bid price and competitive price, but cap at breakeven
        let final_gas_price = min(
            max(bid_gas_price, competitive_gas_price),
            breakeven_gas_price
        );

        // Calculate costs and profitability
        let total_gas_cost = final_gas_price * gas_estimate;
        let net_profit = gross_profit.saturating_sub(total_gas_cost);

        let min_profit = gross_profit * U256::from(self.config.min_profit_margin_bps) / U256::from(10000);
        let is_profitable = net_profit > min_profit;

        GasStrategy {
            base_fee: final_gas_price,
            priority_fee: U256::zero(),
            max_fee_per_gas: final_gas_price,
            gas_limit: gas_estimate,
            net_profit,
            total_gas_cost,
            is_profitable,
        }
    }

    /// Estimate the base fee for the next block using EIP-1559 formula
    ///
    /// # Arguments
    /// * `current_base_fee` - Base fee from the current block
    ///
    /// # Returns
    /// Estimated base fee for the next block
    ///
    /// # Note
    /// EIP-1559 increases base fee by 12.5% if block is full, decreases by 12.5% if empty
    /// We assume a conservative 10% increase for MEV transactions (blocks tend to be full)
    fn estimate_next_base_fee(&self, current_base_fee: U256) -> U256 {
        // Conservative estimate: assume 10% increase
        // In production, this could use historical data and gas usage prediction
        current_base_fee * U256::from(110) / U256::from(100)
    }

    /// Calculate optimal gas price for bundle transactions
    ///
    /// For bundles, we need to consider:
    /// - Total bundle profit (sum of all transactions)
    /// - Individual transaction gas costs
    /// - Bundle inclusion probability
    ///
    /// # Arguments
    /// * `total_bundle_profit` - Total profit from all transactions in bundle
    /// * `individual_gas_estimates` - Gas estimates for each transaction
    /// * `current_base_fee` - Current base fee
    ///
    /// # Returns
    /// Gas strategies for each transaction in the bundle
    pub fn calculate_bundle_strategy(
        &self,
        total_bundle_profit: U256,
        individual_gas_estimates: &[U256],
        current_base_fee: U256,
    ) -> Vec<GasStrategy> {
        let total_gas = individual_gas_estimates.iter().fold(U256::zero(), |acc, &gas| acc + gas);

        // Calculate breakeven for entire bundle
        let bundle_breakeven_gas_price = if total_gas > U256::zero() {
            total_bundle_profit / total_gas
        } else {
            U256::zero()
        };

        // For bundles, use a more conservative strategy
        let bundle_max_gas_price = bundle_breakeven_gas_price
            * U256::from(self.config.max_profit_bid_bps)
            / U256::from(10000);

        let next_base_fee = self.estimate_next_base_fee(current_base_fee);

        // Apply same gas price to all transactions in bundle
        individual_gas_estimates.iter().map(|&gas_estimate| {
            let total_gas_cost = bundle_max_gas_price * gas_estimate;

            GasStrategy {
                base_fee: next_base_fee,
                priority_fee: U256::zero(),
                max_fee_per_gas: bundle_max_gas_price,
                gas_limit: gas_estimate,
                net_profit: U256::zero(), // Calculated at bundle level
                total_gas_cost,
                is_profitable: true, // Determined at bundle level
            }
        }).collect()
    }

    /// Update optimizer configuration
    pub fn set_config(&mut self, config: GasOptimizerConfig) {
        self.config = config;
    }

    /// Get current configuration
    pub fn config(&self) -> &GasOptimizerConfig {
        &self.config
    }
}

impl Default for GasOptimizer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_eip1559_strategy_profitable() {
        let optimizer = GasOptimizer::new();

        let gross_profit = U256::from(1_000_000_000_000_000_000u128); // 1 ETH
        let gas_estimate = U256::from(200_000);
        let current_base_fee = U256::from(50_000_000_000u64); // 50 gwei
        let current_priority_fee = U256::from(2_000_000_000u64); // 2 gwei

        let strategy = optimizer.calculate_eip1559_strategy(
            gross_profit,
            gas_estimate,
            current_base_fee,
            current_priority_fee,
        );

        assert!(strategy.is_profitable);
        assert!(strategy.net_profit > U256::zero());
        assert!(strategy.max_fee_per_gas > current_base_fee);
    }

    #[test]
    fn test_legacy_strategy() {
        let optimizer = GasOptimizer::new();

        let gross_profit = U256::from(500_000_000_000_000_000u128); // 0.5 ETH
        let gas_estimate = U256::from(150_000);
        let current_gas_price = U256::from(30_000_000_000u64); // 30 gwei

        let strategy = optimizer.calculate_legacy_strategy(
            gross_profit,
            gas_estimate,
            current_gas_price,
        );

        assert!(strategy.is_profitable);
        assert!(strategy.base_fee >= current_gas_price);
    }

    #[test]
    fn test_unprofitable_opportunity() {
        let optimizer = GasOptimizer::new();

        // Very small profit with high gas cost
        let gross_profit = U256::from(10_000_000_000_000_000u128); // 0.01 ETH
        let gas_estimate = U256::from(500_000); // High gas
        let current_base_fee = U256::from(100_000_000_000u64); // 100 gwei
        let current_priority_fee = U256::from(2_000_000_000u64);

        let strategy = optimizer.calculate_eip1559_strategy(
            gross_profit,
            gas_estimate,
            current_base_fee,
            current_priority_fee,
        );

        // Should calculate but may not be profitable
        assert!(strategy.total_gas_cost > U256::zero());
    }

    #[test]
    fn test_aggressive_mode() {
        let config = GasOptimizerConfig {
            aggressive_mode: true,
            ..Default::default()
        };
        let optimizer = GasOptimizer::with_config(config);

        let gross_profit = U256::from(2_000_000_000_000_000_000u128); // 2 ETH (high value)
        let gas_estimate = U256::from(200_000);
        let current_base_fee = U256::from(50_000_000_000u64);
        let current_priority_fee = U256::from(2_000_000_000u64);

        let strategy = optimizer.calculate_eip1559_strategy(
            gross_profit,
            gas_estimate,
            current_base_fee,
            current_priority_fee,
        );

        // Aggressive mode should bid higher for high-value opportunities
        assert!(strategy.is_profitable);
    }

    #[test]
    fn test_bundle_strategy() {
        let optimizer = GasOptimizer::new();

        let total_profit = U256::from(1_000_000_000_000_000_000u128); // 1 ETH
        let gas_estimates = vec![
            U256::from(100_000),
            U256::from(150_000),
            U256::from(200_000),
        ];
        let current_base_fee = U256::from(50_000_000_000u64);

        let strategies = optimizer.calculate_bundle_strategy(
            total_profit,
            &gas_estimates,
            current_base_fee,
        );

        assert_eq!(strategies.len(), 3);
        // All transactions should have same gas price in bundle
        assert_eq!(strategies[0].max_fee_per_gas, strategies[1].max_fee_per_gas);
        assert_eq!(strategies[1].max_fee_per_gas, strategies[2].max_fee_per_gas);
    }
}
