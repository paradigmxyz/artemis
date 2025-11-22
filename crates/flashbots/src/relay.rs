use alloy::{consensus::TxEip1559, hex, signers::Signer};
use anyhow::Result;
use jsonrpsee::{http_client::HttpClient, proc_macros::rpc};
use serde::{Deserialize, Serialize};

/// Private transaction for Flashbots relay.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivateTxRequest {
    // The transaction to submit.
    pub tx: String,
    // The maximum block number for which the transaction is valid.
    pub max_block_number: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HexBlockNumber(String);

impl HexBlockNumber {
    pub fn new(block_number: u64) -> Self {
        Self(hex::encode(block_number.to_string()))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlashbotsPrivateTxPreferences {
    fast: bool,
    // TODO: add other supported options
}

impl Default for FlashbotsPrivateTxPreferences {
    fn default() -> Self {
        Self { fast: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlashbotsPrivateTx {
    tx: String,
    max_block_number: HexBlockNumber,
    preferences: Option<FlashbotsPrivateTxPreferences>,
}

#[rpc(client)]
pub trait FlashbotsRpcApi {
    #[method(name = "eth_sendPrivateTransaction")]
    async fn eth_send_private_transaction(
        &self,
        transaction: FlashbotsPrivateTx,
    ) -> RpcResult<String>;
}

/// [`FlashbotsRelay`] is a utility for connecting to the Flashbots relay.
pub struct FlashbotsRelay<S> {
    // HTTP client for requesting the relay.
    client: HttpClient,
    // The relay signer
    signer: S,
}

impl<S> FlashbotsRelay<S> {
    pub fn new(signer: S, rpc_url: String) -> Result<Self> {
        Ok(Self {
            client: HttpClient::builder()
                .build(&rpc_url)
                .expect("correct relay url"),
            signer,
        })
    }
}

impl<S: Signer + Send + Sync> FlashbotsRelay<S> {
    pub async fn send_private_tx(&self, tx: TxEip1559, block_number: u64) -> Result<String> {
        let signed_tx = self
            .signer
            .sign_message(serde_json::to_string(&tx)?.as_bytes())
            .await?;

        let private_tx = FlashbotsPrivateTx {
            tx: signed_tx.to_string(),
            max_block_number: HexBlockNumber::new(block_number),
            preferences: Some(FlashbotsPrivateTxPreferences::default()),
        };

        self.client
            .eth_send_private_transaction(private_tx)
            .await
            .map_err(Into::into)
    }
}
