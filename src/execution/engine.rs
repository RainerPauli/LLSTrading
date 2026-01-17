// File: src/execution/engine.rs
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use log::{info, error};

use std::collections::HashMap;
use crate::execution::state::ExecutionState;
use crate::strategy::profile::ExchangeProfile;
use crate::exchange::binance::binance_futures_connector::BinanceFuturesConnector;
use crate::common::universe::AssetConfig;
use crate::common::types::NormalizedMarketEvent;

pub struct ExecutionEngine {
    connector: Arc<BinanceFuturesConnector>,
    profile: ExchangeProfile,
    states: HashMap<String, ExecutionState>,
    universe: HashMap<String, AssetConfig>,
}

impl ExecutionEngine {
    pub fn new(connector: Arc<BinanceFuturesConnector>, profile: ExchangeProfile, universe: HashMap<String, AssetConfig>) -> Self {
        Self {
            connector,
            profile,
            states: HashMap::new(),
            universe,
        }
    }

    pub async fn sync_state(&mut self, app_state: Arc<std::sync::Mutex<crate::common::app_state::AppState>>) {
        // info!("🔄 Syncing Account State..."); // Spam
        match self.connector.fetch_account_info().await {
            Ok(info) => {
                let mut state = app_state.lock().unwrap();
                state.stats.wallet_balance = info.totalWalletBalance.parse().unwrap_or(0.0);
                state.stats.available_balance = info.availableBalance.parse().unwrap_or(0.0);
                
                // info!("💰 Balance: ${:.2} | Available: ${:.2}", state.stats.wallet_balance, state.stats.available_balance); // Spam

                for pos in info.positions {
                    let amt: f64 = pos.positionAmt.parse().unwrap_or(0.0);
                    if amt.abs() > 0.0 {
                        let symbol = pos.symbol.clone();
                        let side = if amt > 0.0 { "BUY" } else { "SELL" };
                        let entry_price: f64 = pos.entryPrice.parse().unwrap_or(0.0);
                        
                        // info!("⚠️ Found Open Position: {} {} Size: {}", side, symbol, amt.abs()); // Spam
                        
                        // Update Local State
                        let exec_state = self.states.entry(symbol.clone()).or_insert_with(ExecutionState::new);
                        exec_state.status = crate::execution::state::TradeStatus::InPosition {
                            symbol: symbol.clone(),
                            side: side.to_string(),
                            entry_price,
                            size: amt.abs().to_string(),
                            entry_time: SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64,
                        };
                        
                        // Update Dashboard State
                        state.update_position(&symbol, true, 0.0);
                    }
                }
            },
            Err(e) => error!("❌ Failed to sync account: {}", e),
        }
    }

    pub fn update_all_positions(&self, app_state: Arc<std::sync::Mutex<crate::common::app_state::AppState>>) {
        // Collect all updates first, then apply them in one lock
        let mut updates: Vec<(String, f64)> = Vec::new();
        
        {
            let app = app_state.lock().unwrap();
            
            for (symbol, exec_state) in &self.states {
                if let crate::execution::state::TradeStatus::InPosition { side, entry_price, .. } = &exec_state.status {
                    let symbol_clean = symbol.strip_suffix("USDT").unwrap_or(symbol).to_string();
                    
                    // Get current price from app_state markets
                    if let Some(market) = app.markets.get(&symbol_clean) {
                        let current_price = market.price;
                        
                        // Calculate PnL
                        let pnl_pct = if side == "BUY" {
                            (current_price - entry_price) / entry_price
                        } else {
                            (entry_price - current_price) / entry_price
                        };
                        
                        updates.push((symbol_clean, pnl_pct));
                    }
                }
            }
        }
        
        // Now apply all updates
        if !updates.is_empty() {
            let mut app = app_state.lock().unwrap();
            for (symbol_clean, pnl_pct) in updates {
                app.update_position(&symbol_clean, true, pnl_pct);
            }
        }
    }

    pub async fn check_and_execute(&mut self, event: &NormalizedMarketEvent, app_state: Arc<std::sync::Mutex<crate::common::app_state::AppState>>) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
        let symbol = &event.symbol;
        let current_price = event.microprice;

        // Ensure state exists
        let state = self.states.entry(symbol.to_string()).or_insert_with(ExecutionState::new);

        // Debug High Confidence (Commented to reduce spam)
        // if event.confidence > 0.7 {
        //     info!("🔎 HIGH CONF EVENT: {} Conf: {:.2} State: {:?}", symbol, event.confidence, state.status);
        // }

        match &state.status {
            // 1. ENTRY LOGIC
            crate::execution::state::TradeStatus::Flat => {
                if let Some(signal_type) = &event.signal {
                    // Filter: Spread/Slippage Check
                    // Bypass if VACUUM (always wide) OR High Confidence (> 0.8)
                    let is_high_conf = event.confidence > 0.8;
                    let is_vacuum = signal_type == "VACUUM";
                    
                    if !is_vacuum && !is_high_conf && event.effective_spread > (self.profile.slippage_max * current_price) {
                        return; 
                    }

                    // Determine Side based on Signal
                    let side = match signal_type.as_str() {
                        "VACUUM" => if event.imbalance < 0.1 { "SELL" } else { "BUY" },
                        "STOP_RUN" => if event.velocity > 0.0 { "SELL" } else { "BUY" },
                        "REVERSION" => if event.imbalance > 0.8 { "SELL" } else { "BUY" },
                        _ => {
                            return;
                        },
                    };

                    // Filter: Confidence Check
                    if event.confidence < 0.7 {
                        return;
                    }

                    // Get Asset Config
                    if let Some(_config) = self.universe.get(symbol) {
                        // Dynamic Size Calculation: $100 / price (increased from $20 to combat fees)
                        let usd_size = 100.0;
                        let raw_size = usd_size / current_price;

                        // Heuristic or Configured Precision
                        let decimals = if let Some(p) = _config.quantity_precision {
                            p as usize
                        } else {
                            if current_price > 1000.0 { 3usize }
                            else if current_price > 100.0 { 2usize }
                            else if current_price > 10.0 { 1usize }
                            else { 0usize }
                        };

                        let size_str = format!("{:.1$}", raw_size, decimals);

                        // Execute Order
                        if size_str.parse::<f64>().unwrap_or(0.0) == 0.0 {
                            return;
                        }

                        info!("🚀 ATTEMPTING: {} {} ({}) @ {} | Conf: {:.2} | Size: {}", side, symbol, signal_type, current_price, event.confidence, size_str);

                        match self.connector.place_market_order(symbol, side, size_str.clone(), false).await {
                            Ok(order_id) => {
                                info!("✅ FILLED: {} {} ID {}", side, symbol, order_id);
                                state.status = crate::execution::state::TradeStatus::InPosition {
                                    symbol: symbol.to_string(),
                                    side: side.to_string(),
                                    entry_price: current_price,
                                    size: size_str, // Store exact string
                                    entry_time: now,
                                };
                                
                                // Update dashboard to show position is open
                                {
                                    let symbol_clean = symbol.strip_suffix("USDT").unwrap_or(symbol);
                                    let mut state_guard = app_state.lock().unwrap();
                                    state_guard.update_position(symbol_clean, true, 0.0);
                                    state_guard.stats.trades_count += 1;
                                }
                            },
                            Err(e) => {
                                error!("❌ EXECUTION FAILED: {}", e);
                                state.status = crate::execution::state::TradeStatus::Cooldown { until: now + self.profile.cooldown_ms };
                            }
                        }
                    } else {
                        // if is_high_conf { error!("❌ SKIPPED {} (Config Missing in Universe)", symbol); }
                    }
                }
            },
            
            // Log if busy (commented to reduce spam)
            _ => {
                // if event.confidence > 0.7 {
                //      info!("⚠️ SKIPPED {} (Busy: {:?})", symbol, state.status);
                // }
            }

            // 2. EXIT LOGIC (Binance Specific)
            crate::execution::state::TradeStatus::InPosition { side, entry_price, entry_time, size, .. } => {
                // Clone values we need to avoid borrow issues later
                let entry_price_val = *entry_price;
                let size_val = size.clone();
                let side_str = side.clone();
                
                let duration = now - entry_time;
                
                // PnL Calculation
                let pnl_pct = if side == "BUY" {
                    (current_price - entry_price_val) / entry_price_val
                } else {
                    (entry_price_val - current_price) / entry_price_val
                };

                let mut close_reason = None;

                // A. Hard Time Limit (Binance = 30s)
                if duration > self.profile.max_hold_time_ms {
                    close_reason = Some("TIMEOUT");
                }
                // B. Hard Stop (1.5 * Sigma)
                else if pnl_pct < -(1.5 * event.volatility / current_price).max(0.002) { 
                    close_reason = Some("STOP_LOSS");
                }
                // C. Target Exit (0.4 * ATR)
                else if pnl_pct > (0.4 * event.atr / current_price).max(0.004) {
                    close_reason = Some("TAKE_PROFIT");
                }
                // D. Failure Exit (Time > 5s AND No Progress)
                else if duration > 5000 && pnl_pct < 0.001 {
                    close_reason = Some("FAILURE_EXIT");
                }

                // Update dashboard with current PnL (even if not closing yet)
                {
                    let symbol_clean = symbol.strip_suffix("USDT").unwrap_or(symbol);
                    let mut state_guard = app_state.lock().unwrap();
                    state_guard.update_position(symbol_clean, true, pnl_pct);
                }

                if let Some(reason) = close_reason {
                    error!("🛑 EXIT: {} {} | PnL: {:.2}%", symbol, reason, pnl_pct * 100.0);
                    
                    let exit_side = if side_str == "BUY" { "SELL" } else { "BUY" };
                    
                    // Calculate USD PnL before close (for logging)
                    let size_f64: f64 = size_val.parse().unwrap_or(0.0);
                    let usd_pnl = size_f64 * entry_price_val * pnl_pct;
                    
                    match self.connector.place_market_order(symbol, exit_side, size_val.clone(), true).await {
                        Ok(_) => {
                            error!("✅ CLOSED: {} | USD PnL: ${:.2}", symbol, usd_pnl);
                            state.pnl_history.push(pnl_pct);
                            state.status = crate::execution::state::TradeStatus::Cooldown { until: now + self.profile.cooldown_ms };
                            
                            // Update dashboard stats
                            {
                                let symbol_clean = symbol.strip_suffix("USDT").unwrap_or(symbol);
                                let mut state_guard = app_state.lock().unwrap();
                                state_guard.update_position(symbol_clean, false, 0.0);
                                
                                state_guard.stats.total_pnl_usdt += usd_pnl;
                                
                                if usd_pnl > 0.0 {
                                    state_guard.stats.wins += 1;
                                }
                                
                                // Update max drawdown
                                if state_guard.stats.total_pnl_usdt < state_guard.stats.max_drawdown {
                                    state_guard.stats.max_drawdown = state_guard.stats.total_pnl_usdt;
                                }
                            }
                        },
                        Err(e) => {
                            let err_msg = e.to_string();
                            error!("❌ CLOSE FAILED: {}", err_msg);
                            
                            // Handle -2022 (ReduceOnly rejected) -> Means we are already flat or desync
                            if err_msg.contains("-2022") {
                                info!("⚠️ State Mismatch detected (Already Closed?). Resetting to Flat.");
                                state.status = crate::execution::state::TradeStatus::Flat;
                            }
                        }
                    }
                }
            },

            // 3. COOLDOWN LOGIC
            crate::execution::state::TradeStatus::Cooldown { until } => {
                if now > *until {
                    state.status = crate::execution::state::TradeStatus::Flat;
                }
            }
        }
    }

    pub async fn close_all_positions(&mut self) {
        info!("🚨 EMERGENCY SHUTDOWN: Closing all open positions...");
        
        let mut symbols_to_close = Vec::new();
        
        for (symbol, state) in &self.states {
            if let crate::execution::state::TradeStatus::InPosition { side, size, .. } = &state.status {
                symbols_to_close.push((symbol.clone(), side.clone(), size.clone()));
            }
        }

        if symbols_to_close.is_empty() {
            info!("✅ No open positions to close.");
            return;
        }

        for (symbol, side, size) in symbols_to_close {
            let exit_side = if side == "BUY" { "SELL" } else { "BUY" };
            info!("🛑 CLOSING {} ({} {})", symbol, exit_side, size);
            
            match self.connector.place_market_order(&symbol, exit_side, size, true).await {
                Ok(_) => info!("✅ {} CLOSED", symbol),
                Err(e) => error!("❌ FAILED TO CLOSE {}: {}", symbol, e),
            }
        }
    }
}

