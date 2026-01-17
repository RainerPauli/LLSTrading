// File: src/exchange/hyperliquid/ws.rs
use futures_util::{StreamExt, SinkExt};
use tokio_tungstenite::connect_async;
use tungstenite::Message;

use serde_json::json;
use tokio::sync::mpsc;
use log::{info, error};
use crate::common::types::{L2Snapshot, Trade}; // Nutzt deine Core-Types

#[derive(Debug)]
#[allow(dead_code)]
pub enum HLEvent {
    Snapshot(L2Snapshot),
    Trade(Trade),
}

pub struct HyperliquidWs {
    url: String,
}

impl HyperliquidWs {
    pub fn new(is_testnet: bool) -> Self {
        Self {
            url: if is_testnet { 
                "wss://api.hyperliquid-testnet.xyz/ws".to_string() 
            } else { 
                "wss://api.hyperliquid.xyz/ws".to_string() 
            }
        }
    }

    pub async fn connect(&self, symbol: String, _tx: mpsc::UnboundedSender<HLEvent>) {
        let url = self.url.clone();
        tokio::spawn(async move {
            loop {
                match connect_async(&url).await {
                    Ok((ws_stream, _)) => {
                        info!("✅ Connected to HyperLiquid WS ({})", symbol);
                        let (mut write, mut read) = ws_stream.split();

                        // Subscribe L2 & Trades
                        let sub_msg = json!({
                            "method": "subscribe",
                            "subscription": { "type": "l2Book", "coin": symbol }
                        });
                        if let Err(e) = write.send(Message::Text(sub_msg.to_string())).await {
                            error!("Failed to subscribe HL: {}", e);
                            return; 
                        }

                        while let Some(msg) = read.next().await {
                            match msg {
                                Ok(Message::Text(text)) => {
                                    // Parse logic simplified for brevity
                                    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&text) {
                                        if let Some(_data) = parsed.get("data") {
                                            // Mapping Logic here (L2Book -> L2Snapshot)
                                            // ... (Implementation detail: map JSON to struct)
                                        }
                                    }
                                }
                                Err(e) => { error!("HL WS Error: {}", e); break; }
                                _ => {}
                            }
                        }
                    }
                    Err(e) => {
                        error!("❌ HL Connection Failed: {}. Retry in 5s...", e);
                        tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                    }
                }
            }
        });
    }
}
