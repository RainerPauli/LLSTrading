// File: src/execution/engine.rs
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use log::{info, error};

use crate::execution::state::{ExecutionState, TradeStatus};
use crate::strategy::profile::ExchangeProfile;
use crate::exchange::binance::binance_futures_connector::BinanceFuturesConnector;

pub struct ExecutionEngine {
    connector: Arc<BinanceFuturesConnector>,
    profile: ExchangeProfile,
    state: ExecutionState,
}

impl ExecutionEngine {
    pub fn new(connector: Arc<BinanceFuturesConnector>, profile: ExchangeProfile) -> Self {
        Self {
            connector,
            profile,
            state: ExecutionState::new(),
        }
    }

    pub async fn check_and_execute(&mut self, symbol: &str, signal_side: Option<&str>, current_price: f64) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;

        match &self.state.status {
            // 1. ENTRY LOGIC
            TradeStatus::Flat => {
                if let Some(side) = signal_side {
                    info!("🚀 EXECUTION SIGNAL: {} {} @ {}", side, symbol, current_price);
                    
                    // Risk Check: Statische Size für Test (z.B. 0.1 SOL)
                    // ACHTUNG: Auf Futures ist min Notional oft $5. Prüfe Size!
                    let size = "0.2"; // ~20-30$ SOL
                    
                    // Execute Order
                    match self.connector.place_market_order(symbol, side, size.to_string(), false).await {
                        Ok(order_id) => {
                            info!("✅ ORDER FILLED: ID {}", order_id);
                            self.state.status = TradeStatus::InPosition {
                                symbol: symbol.to_string(),
                                side: side.to_string(),
                                entry_price: current_price,
                                size: size.parse().unwrap_or(0.0),
                                entry_time: now,
                            };
                        },
                        Err(e) => {
                            error!("❌ ORDER FAILED: {}", e);
                            // Kurzer Cooldown bei Fehler
                            self.state.status = TradeStatus::Cooldown { until: now + 5000 };
                        }
                    }
                }
            },

            // 2. EXIT LOGIC (Risk Management)
            TradeStatus::InPosition { side, entry_price, entry_time, size, .. } => {
                let duration = now - entry_time;
                
                // PnL Calculation for Long/Short
                let pnl_pct = if side == "BUY" {
                    (current_price - entry_price) / entry_price
                } else {
                    (entry_price - current_price) / entry_price
                };

                let mut close_reason = None;

                // A. Hard Time Limit (Binance = 30s, HL = 1.5s)
                if duration > self.profile.max_hold_time_ms {
                    close_reason = Some("TIMEOUT");
                }
                // B. Stop Loss (Sigma based approximation or static for now)
                else if pnl_pct < -0.002 { // -0.2% Stop
                    close_reason = Some("STOP_LOSS");
                }
                // C. Take Profit (Scalp)
                else if pnl_pct > 0.004 { // +0.4% Target
                    close_reason = Some("TAKE_PROFIT");
                }

                if let Some(reason) = close_reason {
                    info!("🛑 CLOSING POSITION: {} | PnL: {:.2}%", reason, pnl_pct * 100.0);
                    
                    // Close = Opposite Side
                    let exit_side = if side == "BUY" { "SELL" } else { "BUY" };
                    
                    match self.connector.place_market_order(symbol, exit_side, size.to_string(), true).await {
                        Ok(_) => {
                            info!("✅ POSITION CLOSED");
                            self.state.pnl_history.push(pnl_pct);
                            self.state.status = TradeStatus::Cooldown { until: now + 2000 }; // 2s Cooldown
                        },
                        Err(e) => {
                            error!("❌ CLOSE FAILED (EMERGENCY): {}", e);
                            // Retry Logic needed here normally
                        }
                    }
                }
            },

            // 3. COOLDOWN LOGIC
            TradeStatus::Cooldown { until } => {
                if now > *until {
                    info!("❄️ Cooldown finished. Ready.");
                    self.state.status = TradeStatus::Flat;
                }
            }
        }
    }
}
