use crate::types::{Collector, CollectorStream};
use alloy::{
    providers::Provider,
    rpc::types::{Filter, Log},
};
use anyhow::Result;
use async_trait::async_trait;
use futures::StreamExt;

/// A collector that listens for new blockchain event logs based on a [Filter](Filter),
/// and generates a stream of [events](Log).
pub struct LogCollector<P> {
    provider: P,
    filter: Filter,
}

impl<P> LogCollector<P> {
    pub fn new(provider: P, filter: Filter) -> Self {
        Self { provider, filter }
    }
}

/// Implementation of the [`crate::types::Collector`] trait for the [LogCollector](LogCollector).
/// This implementation uses the [PubsubClient](PubsubClient) to subscribe to new logs.
#[async_trait]
impl<P> Collector<Log> for LogCollector<P>
where
    P: Provider + Clone,
{
    async fn get_event_stream(&self) -> Result<CollectorStream<'_, Log>> {
        let stream = self
            .provider
            .subscribe_logs(&self.filter)
            .await?
            .into_stream();
        Ok(Box::pin(stream))
    }
}

pub struct BlockLogCollector<P> {
    provider: P,
    filter: Filter,
}

impl<P> BlockLogCollector<P> {
    pub fn new(provider: P, filter: Filter) -> Self {
        Self { provider, filter }
    }
}

#[async_trait]
impl<P> Collector<Vec<Log>> for BlockLogCollector<P>
where
    P: Provider + Clone,
{
    async fn get_event_stream(&self) -> Result<CollectorStream<'_, Vec<Log>>> {
        let stream = self.provider.subscribe_blocks().await?.into_stream();

        let stream = stream.filter_map(async move |block| {
            tracing::info!(
                block_number = %block.number, block_hash = %block.hash,
                "collect new block",
            );
            let filter = self.filter.clone().at_block_hash(block.hash);
            self.provider.get_logs(&filter).await.ok()
        });
        Ok(Box::pin(stream))
    }
}
