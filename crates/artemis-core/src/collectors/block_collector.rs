use crate::types::{Collector, CollectorStream};
use alloy::{primitives::B256, providers::Provider};
use anyhow::Result;
use async_trait::async_trait;
use tokio_stream::StreamExt;

/// A collector that listens for new blocks, and generates a stream of
/// [events](NewBlock) which contain the block number and hash.
pub struct BlockCollector<P> {
    provider: P,
}

/// A new block event, containing the block number and hash.
#[derive(Debug, Clone)]
pub struct NewBlock {
    pub hash: B256,
    pub number: u64,
}

impl<P> BlockCollector<P> {
    pub fn new(provider: P) -> Self {
        Self { provider }
    }
}

/// Implementation of the [Collector](Collector) trait for the [BlockCollector](BlockCollector).
/// This implementation uses the [PubsubClient](PubsubClient) to subscribe to new blocks.
#[async_trait]
impl<P> Collector<NewBlock> for BlockCollector<P>
where
    P: Provider + Clone,
{
    async fn get_event_stream(&self) -> Result<CollectorStream<'_, NewBlock>> {
        let subscription = self.provider.subscribe_blocks().await?;
        let stream = subscription.into_stream().filter_map(|block| {
            Some(NewBlock {
                hash: block.hash,
                number: block.number,
            })
        });
        Ok(Box::pin(stream))
    }
}
