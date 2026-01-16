// File: src/exchange/hyperliquid/ws.rs
use futures_util::{StreamExt, SinkExt};
use tokio_tungstenite::{connect_async, tungstenite::protocol::Message};
use serde_json::json;
use tokio::sync::mpsc;
use log::{info, error};
use crate::core::types::{L2Snapshot, Trade};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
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

    pub async fn connect(&self, symbol: String, tx: mpsc::UnboundedSender<HLEvent>) {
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
                                    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&text) {
                                        // Handle L2 Updates
                                        if let Some(data) = parsed.get("data") {
                                            if let Some(levels) = data.get("levels") {
                                                // Assuming levels[0] = bids, levels[1] = asks
                                                // Each level: { "px": "...", "sz": "...", "n": ... }
                                                let bids = parse_hl_levels(&levels[0]);
                                                let asks = parse_hl_levels(&levels[1]);
                                                
                                                let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
                                                
                                                let snapshot = L2Snapshot {
                                                    bids,
                                                    asks,
                                                    timestamp: ts,
                                                };
                                                
                                                let _ = tx.send(HLEvent::Snapshot(snapshot));
                                            }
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

fn parse_hl_levels(levels: &serde_json::Value) -> Vec<(f64, f64)> {
    levels.as_array()
        .unwrap_or(&vec![])
        .iter()
        .map(|item| (
            item["px"].as_str().unwrap_or("0").parse().unwrap_or(0.0),
            item["sz"].as_str().unwrap_or("0").parse().unwrap_or(0.0)
        ))
        .collect()
}
