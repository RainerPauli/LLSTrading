// File: src/exchange/binance/l2_stream.rs
use futures_util::StreamExt;
use tokio_tungstenite::connect_async;
use tokio::sync::mpsc;
use serde_json::Value;
use log::{info, error};
use crate::common::types::L2Snapshot;
use tungstenite::Message;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct BinanceL2Stream {
    base_url: String,
}

impl BinanceL2Stream {
    pub fn new(is_testnet: bool) -> Self {
        Self {
            base_url: if is_testnet {
                "wss://stream.binancefuture.com/ws".to_string()
            } else {
                "wss://fstream.binance.com/ws".to_string()
            }
        }
    }

    pub async fn connect(&self, symbol: String, tx: mpsc::UnboundedSender<L2Snapshot>) {
        let stream_url = format!("{}/{}@depth5@100ms", self.base_url, symbol.to_lowercase());
        
        tokio::spawn(async move {
            loop {
                match connect_async(&stream_url).await {
                    Ok((ws_stream, _)) => {
                        info!("✅ Connected to Binance L2 Stream ({})", symbol);
                        let (_, mut read) = ws_stream.split();

                        while let Some(msg) = read.next().await {
                            if let Ok(Message::Text(text)) = msg {
                                if let Ok(json) = serde_json::from_str::<Value>(&text) {
                                    // Parse Binance Depth Update
                                    let bids = parse_levels(&json["b"]);
                                    let asks = parse_levels(&json["a"]);
                                    let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;

                                    let snapshot = L2Snapshot { symbol: symbol.clone(), bids, asks, timestamp: ts };
                                    let _ = tx.send(snapshot);
                                }
                            }
                        }
                    }
                    Err(e) => {
                        error!("❌ Binance WS Error: {}. Retry in 5s...", e);
                        tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                    }
                }
            }
        });
    }
}

fn parse_levels(arr: &Value) -> Vec<(f64, f64)> {
    arr.as_array()
        .unwrap_or(&vec![])
        .iter()
        .map(|item| (
            item[0].as_str().unwrap().parse().unwrap_or(0.0),
            item[1].as_str().unwrap().parse().unwrap_or(0.0)
        ))
        .collect()
}
