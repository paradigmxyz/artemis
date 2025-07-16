use anyhow::Result;
use async_trait::async_trait;
use ethers::types::Transaction;
use fiber::Client;
use alloy::consensus::{Block, TxEnvelope};
use alloy::consensus::transaction::Recovered;
use futures::StreamExt;
use ethereum_consensus::types::mainnet::SignedBeaconBlock;

use artemis_core::types::{Collector, CollectorStream};

const FIBER_DEFAULT_URL: &str = "beta.fiberapi.io:8080";

/// Possible events emitted by the Fiber collector.
#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
#[allow(missing_docs)]
pub enum Event {
    Transaction(Transaction),
    ExecutionPayload(Block<TxEnvelope>),
    BeaconBlock(SignedBeaconBlock),
}

/// Fiber collector stream type, used to specify which stream to subscribe to.
pub enum StreamType {
    /// Subscribe to new pending transactions as seen by the Fiber network.
    Transactions,
    /// Subscribe to new [ExecutionPayload]s, which contain both the block header and the full
    /// transaction objects as [ethers::types::Transaction]s.
    ExecutionPayloads,
    /// Subscribe to new [SignedBeaconBlock]s, which contain the consensus-layer block info.
    BeaconBlocks,
}

/// A Fiber collector that subscribes to the specified stream type.
pub struct FiberCollector {
    /// The Fiber-rs client
    client: Client,
    /// The Fiber API key
    api_key: String,
    /// The type of stream to subscribe to
    ty: StreamType,
}

impl FiberCollector {
    /// Initialize a new Fiber collector.
    ///
    /// ## Arguments
    /// - `api_key`: The Fiber API key to use
    /// - `ty`: The type of stream to subscribe to
    pub async fn new(api_key: String, ty: StreamType) -> Self {
        let client = Client::connect(FIBER_DEFAULT_URL, api_key.clone())
            .await
            .expect("failed to connect to Fiber");

        Self {
            client,
            api_key,
            ty,
        }
    }

    /// Optionally set the Fiber endpoint, overriding the default
    pub async fn set_fiber_endpoint(&mut self, endpoint: impl Into<String>) {
        self.client = Client::connect(endpoint.into(), self.api_key.clone())
            .await
            .expect("failed to connect to Fiber");
    }

    /// Get the event stream for the specified stream type.
    pub async fn get_event_stream(&self) -> Result<CollectorStream<'_, Event>> {
        match self.ty {
            StreamType::Transactions => {
                let stream = self.client.subscribe_new_transactions(None).await;
                let stream = stream.map(|recovered_tx: Recovered<TxEnvelope>| {
                    // Convert Recovered<TxEnvelope> to Transaction
                    let _tx_envelope = recovered_tx.into_inner();
                    // TODO: 实现 TxEnvelope 到 ethers::types::Transaction 的转换
                    Event::Transaction(Transaction::default())
                });
                Ok(Box::pin(stream))
            }
            StreamType::ExecutionPayloads => {
                let stream = self.client.subscribe_new_execution_payloads().await;
                let stream = stream.map(Event::ExecutionPayload);
                Ok(Box::pin(stream))
            }
            StreamType::BeaconBlocks => {
                let stream = self.client.subscribe_new_beacon_blocks().await;
                let stream = stream.map(Event::BeaconBlock);
                Ok(Box::pin(stream))
            }
        }
    }
}

#[async_trait]
impl Collector<Event> for FiberCollector {
    async fn get_event_stream(&self) -> Result<CollectorStream<'_, Event>> {
        self.get_event_stream().await
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use artemis_core::engine::Engine;
    use ethers::types::Action;

    use crate::Event;
    use crate::FiberCollector;
    use crate::StreamType;

    #[tokio::test]
    async fn test_fiber_collector_txs() -> Result<()> {
        if let Ok(api_key) = std::env::var("FIBER_TEST_KEY") {
            let fiber_collector = FiberCollector::new(api_key, StreamType::Transactions).await;

            let mut engine: Engine<Event, Action> = Engine::default();
            engine.add_collector(Box::new(fiber_collector));

            if let Ok(mut set) = engine.run().await {
                while let Some(res) = set.join_next().await {
                    println!("res: {:?}", res);
                }
            }
        } else {
            println!("Skipping Fiber test, no API key found in FIBER_TEST_KEY env var");
        }

        Ok(())
    }
}
