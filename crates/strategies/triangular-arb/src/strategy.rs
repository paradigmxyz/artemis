use alloy::{
    primitives::{U256, aliases::U112},
    providers::Provider,
    sol_types::SolEvent,
};
use anyhow::Result;
use artemis_core::types::Strategy;
use async_trait::async_trait;

use crate::{
    bindings::{self},
    config::StrategyConfig,
    types::{Action, Event, ReservesStorage, SwapData, TriangularArbitrage},
};

pub struct TriangularArbitrageStrategy<P> {
    /// Strategy configuration.
    config: StrategyConfig,
    /// Arbitrage necessary data storage.
    storage: ReservesStorage,
    /// Arbitrage contract instance
    arb_contract: bindings::TriangularArbBot::TriangularArbBotInstance<P>,
    /// Ethereum RPC provider
    provider: P,
}

impl<P: Provider + Clone> TriangularArbitrageStrategy<P> {
    pub async fn new(provider: P, config: StrategyConfig) -> Result<Self> {
        let arb_contract = bindings::TriangularArbBot::new(config.arb_contract, provider.clone());
        Ok(Self {
            config,
            storage: ReservesStorage::new(),
            arb_contract,
            provider,
        })
    }
}

#[async_trait]
impl<P> Strategy<Event, Action> for TriangularArbitrageStrategy<P>
where
    P: Provider + Clone,
{
    async fn sync_state(&mut self) -> Result<()> {
        // Fetch reserves for whitelisted pairs and update the storage.
        for pair in self.config.whitelisted_pairs.iter() {
            let pair_instance = bindings::IUniswapV2Pair::new(*pair, self.provider.clone());

            match pair_instance.getReserves().call().await {
                Ok(res) => {
                    // Here use `unwrap` because we assume that the pair is whitelisted
                    // and thus the tokens are known.
                    let token0 = pair_instance.token0().call().await.unwrap();
                    let token1 = pair_instance.token1().call().await.unwrap();

                    self.storage
                        .update_reserves(*pair, (res.reserve0, res.reserve1));

                    self.storage.update_pair_to_tokens(*pair, (token0, token1));

                    self.storage.update_token_to_pairs(token0, *pair);
                    self.storage.update_token_to_pairs(token1, *pair);
                }
                Err(err) => {
                    tracing::error!(
                        "Receive error while fetching reserves for pair: {:?} because of {:?}",
                        pair,
                        err
                    );
                }
            };
        }

        Ok(())
    }

    /// Process an event, and return an action if needed.
    async fn process_event(&mut self, event: Event) -> Vec<Action> {
        let Event::BlockLogs(logs) = event;

        // Update reserves in storage.
        logs.into_iter().for_each(|log| {
            // Try parse log and verify that it was from whitelisted pair.
            if let Ok(log) = bindings::IUniswapV2Pair::Sync::decode_log(&log.inner)
                && self.config.whitelisted_pairs.contains(&log.address)
            {
                self.storage
                    .update_reserves(log.address, (log.reserve0, log.reserve1));
            };
        });

        let mut arbitrages = match find_arbitrages(&self.storage) {
            Ok(arbs) => arbs,
            Err(err) => {
                tracing::error!("failed to find arbitrages because of error: {err}");
                return vec![];
            }
        };

        if arbitrages.is_empty() {
            return vec![];
        }

        tracing::info!("Found arbitrages: {:?}", arbitrages.len());
        for arb in arbitrages.iter() {
            tracing::info!(arbitrage = ?arb, "Arbitrage info");
        }

        let first = arbitrages.pop().unwrap();
        let TriangularArbitrage { amount_in, swap } = first;
        let tx = match self
            .arb_contract
            .execute(swap.path, swap.start_with, amount_in)
            .into_transaction_request()
            .build_1559()
        {
            Ok(tx1559) => tx1559,
            Err(err) => {
                tracing::error!("Failed to build TxEip1559: {err:?}");
                return vec![];
            }
        };

        return vec![Action::SubmitTxToFlashbots(tx)];
    }
}

fn find_arbitrages(storage_data: &ReservesStorage) -> Result<Vec<TriangularArbitrage>> {
    let potential_swaps = find_potential_arbitrages(storage_data)?;

    let mut arbs = vec![];
    for swap in potential_swaps {
        let amount_in = find_best_amount_in(&swap, storage_data);
        let Some(amount_in) = amount_in else {
            continue;
        };
        let amount_in = U112::from(amount_in);
        //     tracing::error!(amount_in = %amount_in, "amount in too large to convert it into U112");
        //     continue;
        // };
        arbs.push(TriangularArbitrage { amount_in, swap })
    }

    Ok(arbs)
}

// TODO
// По факту, я на каждый блок заново перебираю все пары.
// Это неэффективно, но для начала сойдет.
// Можно заранее найти все возможные треугольники и хранить их в памяти, потом просто пробежаться по ним и найти подходящие.

// Possible solution
// struct TriangleSwap<const N: usize> {
//     pairs: [Address; N],
// }
fn find_potential_arbitrages(storage: &ReservesStorage) -> Result<Vec<SwapData>> {
    // Here is a naive implementation that finds a triangular arbitrage opportunity.
    // It iterates over all pairs and checks if there is a triangular arbitrage opportunity.
    let mut potential_arbs = vec![];

    for (token1, pairs) in storage.token_to_pairs_iter() {
        for pair1 in pairs {
            let token2 = storage
                .pair_to_tokens
                .get(&pair1)
                .map(|v| {
                    let (t0, t1) = v.value();
                    if *t0 == token1 { *t1 } else { *t0 }
                })
                .expect("Pair must have tokens");

            let Some(pairs2) = storage
                .token_to_pairs
                .get(&token2)
                .map(|v| v.value().clone())
            else {
                continue;
            };

            for pair2 in pairs2 {
                if pair1 == pair2 {
                    continue; // Skip the same pair
                }

                let token3 = storage
                    .pair_to_tokens
                    .get(&pair2)
                    .map(|v| {
                        let (t0, t1) = v.value();
                        if *t0 == token2 { *t1 } else { *t0 }
                    })
                    .expect("Pair must have tokens");

                let Some(pairs3) = storage
                    .token_to_pairs
                    .get(&token3)
                    .map(|v| v.value().clone())
                else {
                    continue;
                };

                for pair3 in pairs3 {
                    if *pair1 == *pair3 || *pair2 == *pair3 {
                        continue; // Skip the same pair
                    }

                    if let Some(v) = storage.pair_to_tokens.get(&pair3) {
                        let (t0, t1) = v.value();
                        if *t0 == token1 || *t1 == token1 {
                            let swap = SwapData {
                                path: vec![pair1, pair2, pair3],
                                start_with: token1,
                            };
                            if is_potential_arbitrage(&swap, storage) {
                                potential_arbs.push(swap);
                            }
                        }
                    };
                }
            }
        }
    }

    Ok(potential_arbs)
}

fn is_potential_arbitrage(swap: &SwapData, storage: &ReservesStorage) -> bool {
    let mut logs_sum = 0.0;
    let mut token_in = swap.start_with;

    for pair in swap.path.iter() {
        let (reserves0, reserves1) = storage.reserves.get(pair).map(|v| *v.value()).unwrap();
        let (token0, token1) = *storage.pair_to_tokens.get(pair).unwrap();
        if token0 == token_in {
            logs_sum += reserves0.approx_log2() - reserves1.approx_log2();
            token_in = token1;
        } else {
            logs_sum += reserves1.approx_log2() - reserves0.approx_log2();
            token_in = token0;
        }
    }

    logs_sum.gt(&0.0)
}

fn find_best_amount_in(swap: &SwapData, storage: &ReservesStorage) -> Option<U256> {
    let mut global_amount_in = U256::from(1_000_000); // 
    let mut best_profit = U256::ZERO;

    loop {
        let mut amount_in = global_amount_in;
        let mut token_in = swap.start_with;
        for pair in swap.path.iter() {
            let (reserve0, reserve1) = *storage.reserves.get(&pair.clone()).unwrap();
            let (reserve0, reserve1) = (U256::from(reserve0), U256::from(reserve1));
            let (token0, token1) = storage
                .pair_to_tokens
                .get(pair)
                .map(|v| *v.value())
                .unwrap();
            if token0 == token_in {
                amount_in = swap_amount_out(amount_in, reserve0, reserve1);
                token_in = token1;
            } else {
                amount_in = swap_amount_out(amount_in, reserve1, reserve0);
                token_in = token0;
            }
        }

        if amount_in < global_amount_in {
            // Not an arbitrage for this amount_in
            break;
        }
        let profit = amount_in - global_amount_in;
        if profit > best_profit {
            best_profit = profit;
            global_amount_in += U256::from(100);
        } else {
            // Swap degradation, no need to continue
            break;
        }
    }

    (best_profit > U256::ZERO).then_some(global_amount_in)
}

// For Uniswap V2 commission is 0.3%
fn swap_amount_out(amount_in: U256, reserve_in: U256, reserve_out: U256) -> U256 {
    let amount_in_with_fee = amount_in * U256::from(997);
    let reserve_out_with_fee = reserve_out
        .checked_mul(amount_in_with_fee)
        .expect("multiplication with overflowing");

    reserve_out_with_fee
        .checked_div(reserve_in * U256::from(1000) + amount_in_with_fee)
        .expect("div overflowing")
}
