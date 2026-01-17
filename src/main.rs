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
use log::info;

// Imports
use crate::strategy::profile::ExchangeProfile;
use crate::exchange::binance::{BinanceFeatureFilter, BinanceL2Stream};
use crate::common::types::L2Snapshot;
use crate::common::universe::Universe;
use crate::execution::engine::ExecutionEngine;
use crate::exchange::binance::binance_futures_connector::BinanceFuturesConnector;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // 1. Init Env & Logging
    dotenv().ok();
    // Clean dashboard - no logs visible
    unsafe { std::env::set_var("RUST_LOG", "error"); }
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
    // let _hl_profile = ExchangeProfile::hyperliquid();
    let bin_profile = ExchangeProfile::binance_futures();

    // 5. Connectors Init
    let api_key = std::env::var("BINANCE_API_KEY").unwrap_or_else(|_| "TEST_KEY".to_string());
    let api_secret = std::env::var("BINANCE_API_SECRET").unwrap_or_else(|_| "TEST_SECRET".to_string());
    let bin_connector = Arc::new(BinanceFuturesConnector::new(api_key, api_secret, true));
    
    // Load Universe
    let universe = Universe::load();
    let mut execution = ExecutionEngine::new(bin_connector.clone(), bin_profile.clone(), universe.clone());
    
    // Sync State
    execution.sync_state(app_state.clone()).await;

    // 6. Setup Channels & WebSockets
    // let (hl_tx, mut hl_rx) = mpsc::unbounded_channel();
    let (bin_tx, mut bin_rx) = mpsc::unbounded_channel::<L2Snapshot>();

    // let hl_ws = Arc::new(HyperliquidWs::new(true));
    let bin_ws = Arc::new(BinanceL2Stream::new(true));
    let mut bin_filter = BinanceFeatureFilter::new(bin_profile);

    // Iterate over Universe and spawn tasks
    {
        let mut state = app_state.lock().unwrap();
        for (symbol_usdt, _config) in &universe {
            // Register Asset
            let symbol_clean = symbol_usdt.strip_suffix("USDT").unwrap_or(symbol_usdt);
            state.register_asset(symbol_clean);

            // Connect Hyperliquid (Clean Symbol)
            /*
            let hl_ws_clone = hl_ws.clone();
            let hl_tx_clone = hl_tx.clone();
            let sym_hl = symbol_clean.to_string();
            tokio::spawn(async move {
                hl_ws_clone.connect(sym_hl, hl_tx_clone).await;
            });
            */

            // Connect Binance (USDT Symbol)
            let bin_ws_clone = bin_ws.clone();
            let bin_tx_clone = bin_tx.clone();
            let sym_bin = symbol_usdt.clone();
            tokio::spawn(async move {
                bin_ws_clone.connect(sym_bin, bin_tx_clone).await;
            });
        }
    }

    // 7. MAIN EVENT LOOP
    loop {
        tokio::select! {
            _ = shutdown_rx.recv() => {
                info!("🔻 Shutdown signal received. Cleaning up...");
                execution.close_all_positions().await;
                info!("👋 Bye.");
                break;
            }
            
            // --- HYPERLIQUID TRACK ---
            /*
            Some(_event) = hl_rx.recv() => {
                // Update AppState (Simplified)
                // In a real scenario, we would update the orderbook/price here
            }
            */

            // --- BINANCE TRACK ---
            Some(snapshot) = bin_rx.recv() => {
                let symbol = snapshot.symbol.clone();
                let _raw_spread = snapshot.asks[0].0 - snapshot.bids[0].0;
                let clean_event = bin_filter.process_snapshot(&symbol, &snapshot);
                let current_price = (clean_event.best_bid + clean_event.best_ask) / 2.0;

                // Update AppState for Dashboard
                {
                    let mut state = app_state.lock().unwrap();
                    let symbol_clean = symbol.strip_suffix("USDT").unwrap_or(&symbol);
                    state.update_market(
                        symbol_clean, 
                        current_price, 
                        clean_event.effective_spread, 
                        clean_event.imbalance,
                        clean_event.volatility,
                        clean_event.atr,
                        clean_event.velocity,
                        clean_event.signal.clone(),
                        clean_event.confidence
                    );
                }

                // Signal & Execution
                execution.check_and_execute(&clean_event, app_state.clone()).await;
                
                // Update PnL for all open positions
                execution.update_all_positions(app_state.clone());
            }
        }
    }

    // Cleanup
    let _ = tui_handle.await;
    Ok(())
}
