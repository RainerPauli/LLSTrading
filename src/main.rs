// File: src/main.rs
mod common;
mod exchange;
mod strategy;
mod features;
mod execution;
mod utils;
mod ui;

use std::sync::Arc;
use tokio::sync::mpsc;

use dotenv::dotenv;

// Imports
use crate::strategy::profile::ExchangeProfile;
use crate::exchange::binance::{BinanceFeatureFilter, BinanceL2Stream};
use crate::exchange::hyperliquid::ws::HyperliquidWs;
use crate::common::types::L2Snapshot;
use crate::execution::engine::ExecutionEngine;
use crate::exchange::binance::binance_futures_connector::BinanceFuturesConnector;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // 1. Init Env & Logging
    dotenv().ok();
    // Disable default logging to console because TUI needs stdout
    if std::env::var("RUST_LOG").is_err() {
        unsafe { std::env::set_var("RUST_LOG", "error"); } 
    }
    env_logger::init();

    // 2. Init AppState & TUI
    let app_state = Arc::new(std::sync::Mutex::new(crate::common::app_state::AppState::new()));
    let (shutdown_tx, mut shutdown_rx) = mpsc::channel(1);
    
    let mut tui = crate::ui::dashboard::TuiEngine::new(app_state.clone(), shutdown_tx);

    // 3. Spawn TUI Task
    let tui_handle = tokio::spawn(async move {
        if let Err(e) = tui.run().await {
            eprintln!("TUI Error: {}", e);
        }
    });

    // 4. Load Profiles
    let _hl_profile = ExchangeProfile::hyperliquid();
    let bin_profile = ExchangeProfile::binance_futures();

    // 5. Connectors Init
    let api_key = std::env::var("BINANCE_API_KEY").unwrap_or_else(|_| "TEST_KEY".to_string());
    let api_secret = std::env::var("BINANCE_API_SECRET").unwrap_or_else(|_| "TEST_SECRET".to_string());
    let bin_connector = Arc::new(BinanceFuturesConnector::new(api_key, api_secret, true));
    let mut execution = ExecutionEngine::new(bin_connector.clone(), bin_profile.clone());

    // 6. Setup Channels & WebSockets
    let symbol = "SOL".to_string();
    let symbol_usdt = symbol.clone() + "USDT";
    
    // Register Asset for Dashboard
    {
        let mut state = app_state.lock().unwrap();
        state.register_asset(&symbol);
    }
    
    let (hl_tx, mut hl_rx) = mpsc::unbounded_channel();
    let (bin_tx, mut bin_rx) = mpsc::unbounded_channel::<L2Snapshot>();

    let hl_ws = HyperliquidWs::new(true);
    hl_ws.connect(symbol.clone(), hl_tx).await;

    let bin_ws = BinanceL2Stream::new(true);
    bin_ws.connect(symbol_usdt.clone(), bin_tx).await;

    let bin_filter = BinanceFeatureFilter::new(bin_profile);

    // 7. MAIN EVENT LOOP
    loop {
        tokio::select! {
            _ = shutdown_rx.recv() => {
                break;
            }
            
            // --- HYPERLIQUID TRACK ---
            Some(_event) = hl_rx.recv() => {
                // Update AppState (Simplified)
                // In a real scenario, we would update the orderbook/price here
            }

            // --- BINANCE TRACK ---
            Some(snapshot) = bin_rx.recv() => {
                let _raw_spread = snapshot.asks[0].0 - snapshot.bids[0].0;
                let clean_event = bin_filter.process_snapshot(&symbol, &snapshot);
                let current_price = (clean_event.best_bid + clean_event.best_ask) / 2.0;

                // Update AppState for Dashboard
                {
                    let mut state = app_state.lock().unwrap();
                    state.update_market(&symbol, current_price, clean_event.effective_spread, clean_event.imbalance);
                    
                    if clean_event.imbalance < 0.1 {
                        state.log(format!("⚠️ VACUUM (Bid): {:.2}", clean_event.imbalance));
                    }
                }

                // Signal & Execution
                let mut signal = None;
                if clean_event.imbalance < 0.1 { signal = Some("SELL"); }
                else if clean_event.imbalance > 0.9 { signal = Some("BUY"); }

                execution.check_and_execute(&symbol_usdt, signal, current_price).await;
            }
        }
    }

    // Cleanup
    let _ = tui_handle.await;
    Ok(())
}
