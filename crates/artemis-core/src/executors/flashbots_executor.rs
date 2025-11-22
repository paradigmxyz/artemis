use alloy::{consensus::TxEip1559, providers::Provider, signers::Signer};
use anyhow::Result;
use async_trait::async_trait;

use crate::types::Executor;
use artemis_flashbots::FlashbotsRelay;

pub struct SubmitTxToFlashbots {
    pub tx: TxEip1559,
}

pub struct FlashbotsExecutor<P, S> {
    provider: P,
    fb_relay: FlashbotsRelay<S>,
}

impl<P, S: Signer> FlashbotsExecutor<P, S> {
    pub fn new(provider: P, relay_signer: S, relay_url: String) -> Result<Self> {
        let fb_relay = FlashbotsRelay::new(relay_signer, relay_url)?;
        Ok(Self { provider, fb_relay })
    }
}

#[async_trait]
impl<P: Provider, S: Signer + Send + Sync> Executor<SubmitTxToFlashbots>
    for FlashbotsExecutor<P, S>
{
    // Send a bundle to transactions to the Flashbots relay.
    async fn execute(&self, action: SubmitTxToFlashbots) -> Result<()> {
        let block_number = self.provider.get_block_number().await?;

        match self.fb_relay.send_private_tx(action.tx, block_number).await {
            Ok(response) => {
                tracing::info!("Private transaction sent successfully: {:?}", response);
            }
            Err(err) => {
                tracing::error!("Failed to send private transaction to relay: {:?}", err);
            }
        };

        Ok(())
    }
}
