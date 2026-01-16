// File: src/main.rs
mod core;
mod exchange;
mod strategy;
mod features;
mod execution;
mod utils;

use std::sync::Arc;
use tokio::sync::mpsc;
use log::{info, warn};
use dotenv::dotenv;

// Imports
use crate::strategy::profile::ExchangeProfile;
use crate::exchange::binance::{BinanceFeatureFilter, BinanceL2Stream};
use crate::exchange::hyperliquid::ws::HyperliquidWs;
use crate::core::types::L2Snapshot;
use crate::execution::engine::ExecutionEngine;
use crate::exchange::binance::binance_futures_connector::BinanceFuturesConnector;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // 1. Init Env & Logging
    dotenv().ok();
    if std::env::var("RUST_LOG").is_err() {
        unsafe { std::env::set_var("RUST_LOG", "info"); }
    }
    env_logger::init();

    info!(">>> THE ALLIANCE: LLST Engine Initiated <<<");
    info!("Target: HyperLiquid (Truth) vs. Binance (Noise)");

    let symbol = "SOL".to_string(); // Unser Test-Asset (Volatil & Liquid)
    let symbol_usdt = symbol.clone() + "USDT";

    // 2. Load Profiles
    let hl_profile = ExchangeProfile::hyperliquid();
    let bin_profile = ExchangeProfile::binance_futures();

    info!("Loaded Profile [HL]: Vacuum Threshold = {}, Max Hold = {}ms", hl_profile.vacuum_threshold, hl_profile.max_hold_time_ms);
    info!("Loaded Profile [BN]: Vacuum Threshold = {}, Stop Sigma = {}", bin_profile.vacuum_threshold, bin_profile.stop_loss_sigma);

    // 4. Connectors Init
    // Init Futures Connector (Testnet=true)
    let api_key = std::env::var("BINANCE_API_KEY").unwrap_or_else(|_| "TEST_KEY".to_string());
    let api_secret = std::env::var("BINANCE_API_SECRET").unwrap_or_else(|_| "TEST_SECRET".to_string());
    
    let bin_connector = Arc::new(BinanceFuturesConnector::new(api_key, api_secret, true));
    
    // Init Execution Engine
    let mut execution = ExecutionEngine::new(bin_connector.clone(), bin_profile.clone());

    // 3. Setup Channels
    let (hl_tx, mut hl_rx) = mpsc::unbounded_channel();
    let (bin_tx, mut bin_rx) = mpsc::unbounded_channel::<L2Snapshot>();

    // 4. Start Websockets
    let hl_ws = HyperliquidWs::new(true); // Testnet
    hl_ws.connect(symbol.clone(), hl_tx).await;

    let bin_ws = BinanceL2Stream::new(true); // Testnet
    bin_ws.connect(symbol_usdt.clone(), bin_tx).await;

    // 5. Setup Feature Filter (The Lie Detector)
    let bin_filter = BinanceFeatureFilter::new(bin_profile);

    // 6. MAIN EVENT LOOP
    info!(">>> Starting Event Loop. Waiting for data...");
    
    loop {
        tokio::select! {
            // --- HYPERLIQUID TRACK (The Truth) ---
            Some(event) = hl_rx.recv() => {
                // HL Daten sind "rein". Wir nutzen sie direkt.
                info!("[HL] Event received: {:?}", event); 
            }

            // --- BINANCE TRACK (The Noise) ---
            Some(snapshot) = bin_rx.recv() => {
                // A. ROHDATEN ANALYSE
                let raw_spread = snapshot.asks[0].0 - snapshot.bids[0].0;
                
                // B. FILTERUNG (Lügen entfernen)
                let clean_event = bin_filter.process_snapshot(&symbol, &snapshot);
                let current_price = (clean_event.best_bid + clean_event.best_ask) / 2.0;
                
                // C. VERGLEICH LOGGEN (Nur bei signifikanter Abweichung)
                if (clean_event.effective_spread - raw_spread).abs() > 0.0001 {
                    info!(
                        "[BN FILTER] Raw Spread: {:.4} -> Effective: {:.4} | Fake Liquidity Removed! | Microprice: {:.4}",
                        raw_spread, clean_event.effective_spread, clean_event.microprice
                    );
                }

                // --- SIGNAL GENERATION ---
                let mut signal = None;

                // VACUUM LOGIC
                if clean_event.imbalance < 0.1 {
                    // Bid Collapse -> Short
                    signal = Some("SELL");
                    warn!("⚠️ POTENTIAL VACUUM on Binance (Bid Side Collapse) - Effective Imbal: {:.2} | Best Bid: {:.2}", clean_event.imbalance, clean_event.best_bid);
                } else if clean_event.imbalance > 0.9 {
                    // Ask Collapse -> Long
                    signal = Some("BUY");
                }

                // --- EXECUTION TRIGGER ---
                // Hier übergeben wir das Signal (oder None) an die Engine
                // Die Engine prüft intern, ob wir schon im Trade sind
                execution.check_and_execute(&symbol_usdt, signal, current_price).await;
            }
        }
    }
}
