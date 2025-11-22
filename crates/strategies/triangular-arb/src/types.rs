use alloy::{
    consensus::TxEip1559,
    primitives::{Address, Uint},
    rpc::types::{Filter, Log},
    sol_types::SolEvent,
};
use dashmap::DashMap;

type U112 = Uint<112, 2>;

/// Core Action enum for the current strategy.
#[derive(Debug, Clone)]
pub enum Action {
    SubmitTxToFlashbots(TxEip1559),
    NoAction,
}

/// Core Event enum for the current strategy.
#[derive(Debug, Clone)]
pub enum Event {
    BlockLogs(Vec<Log>),
}

#[derive(Debug, Clone)]
pub struct SwapData {
    /// The path of the arbitrage pairs.
    pub path: Vec<Address>,
    /// The address of the token to start the arbitrage with.
    pub start_with: Address,
}

/// [`TriangularArbitrage`] represents a triangular arbitrage for executing a arbitrage.
#[derive(Debug, Clone)]
pub struct TriangularArbitrage {
    /// The amount of the first token to swap.
    pub amount_in: U112,
    // The data for the swaps.
    pub swap: SwapData,
}

/// [`ReservesStorage`] is a thread-safe storage for reserves of Uniswap V2 pairs.
/// It implements a logic to get and update reserves for pairs.
pub(crate) struct ReservesStorage {
    /// A map of reserves for each pair.
    pub(crate) reserves: DashMap<Address, (U112, U112)>,
    /// A map of pairs to their tokens.
    pub(crate) pair_to_tokens: DashMap<Address, (Address, Address)>,
    /// A map of token to pairs containing it.
    pub(crate) token_to_pairs: DashMap<Address, Vec<Address>>,
}

impl ReservesStorage {
    pub fn new() -> Self {
        Self {
            reserves: DashMap::new(),
            pair_to_tokens: DashMap::new(),
            token_to_pairs: DashMap::new(),
        }
    }

    pub fn token_to_pairs_iter(&self) -> impl Iterator<Item = (Address, Vec<Address>)> {
        self.token_to_pairs.clone().into_iter().map(|v| (v.0, v.1))
    }

    /// Updates the reserves for a given pair.
    pub fn update_reserves(&self, pair: Address, reserves: (U112, U112)) {
        let _old_reserves = self.reserves.insert(pair, reserves);
    }

    /// Updates the pairs connected to a given token.
    /// If the token is not present, it will be added.
    pub fn update_token_to_pairs(&self, token: Address, pair: Address) {
        self.token_to_pairs
            .entry(token)
            .and_modify(|pairs| pairs.push(pair))
            .or_insert(vec![pair]);
    }

    /// Updates the pair tokens for a given pair.
    /// If the pair is not present, it will be added.
    pub fn update_pair_to_tokens(&self, pair: Address, tokens: (Address, Address)) {
        self.pair_to_tokens.insert(pair, tokens);
    }
}

/// This function returns a filter for UniswapV2 pair swap events.
/// Filter will be used in [`artemis_core::collectors::log_collector::LogCollector`].
pub fn uniswap_v2_log_filter(pairs: impl Iterator<Item = Address>) -> Filter {
    // Create a filter for Sync events.
    // Sync event provides the current reserves of the pair.
    let mut filter =
        Filter::new().event_signature(crate::bindings::IUniswapV2Pair::Sync::SIGNATURE_HASH);

    pairs.into_iter().for_each(|pair| {
        filter.address.insert(pair);
    });

    filter
}
