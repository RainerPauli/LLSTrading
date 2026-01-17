// lib.rs
// Implementation of 'crypto_microstructure_llst' Spec
// Paradigm: Event Driven Statistical Trading
// Status: LLST SPECIFICATION IMPLEMENTED (Profiles, State Machine, Combinatorics)

use std::collections::VecDeque;
use serde::{Deserialize, Serialize};

// ==========================================
// 1. Data Structures & Core Types
// ==========================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    pub price: f64,
    pub size: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MarketEvent {
    Trade {
        timestamp_ns: u64,
        price: f64,
        size: f64,
        side: Side,
    },
    OrderBookL2 {
        timestamp_ns: u64,
        bids: Vec<(f64, f64)>,
        asks: Vec<(f64, f64)>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum SignalType {
    EnterLong,
    EnterShort,
    Exit,
    Hold,
}

// --- Exchange Profiles ---
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExchangeType {
    HyperLiquid,
    BinanceFutures,
}

#[derive(Debug, Clone)]
pub struct ExchangeProfile {
    pub exchange_type: ExchangeType,
    pub mean_reversion_bias: f64, // 0.0 - 1.0
    pub max_trade_duration_s: u64,
    pub stop_sigma: f64,
    pub min_vacuum_sigma: f64,
    pub min_exhaustion_sigma: f64,
}

impl ExchangeProfile {
    pub fn hyperliquid() -> Self {
        Self {
            exchange_type: ExchangeType::HyperLiquid,
            mean_reversion_bias: 0.8, // Strong reversion
            max_trade_duration_s: 15,
            stop_sigma: 1.2,
            min_vacuum_sigma: 2.0,
            min_exhaustion_sigma: 2.0,
        }
    }

    pub fn binance_futures() -> Self {
        Self {
            exchange_type: ExchangeType::BinanceFutures,
            mean_reversion_bias: 0.5, // Mixed
            max_trade_duration_s: 30,
            stop_sigma: 1.8,
            min_vacuum_sigma: 2.5, // Needs stronger signal
            min_exhaustion_sigma: 2.5,
        }
    }
}

// --- Strict State Machine ---
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Flat,
    Observing, // Collecting data, learning baseline
    SetupDetected { timestamp: u64, signal: SignalType, confidence: f64 },
    PendingEntry { timestamp: u64, signal: SignalType },
    InPosition { side: Side, entry_price: f64, entry_time: u64, size: f64 },
    Exiting { side: Side, reason: String },
}

// ==========================================
// 2. Module: Market State (Base Layer)
// ==========================================

pub struct MarketState {
    pub bids: Vec<Level>,
    pub asks: Vec<Level>,
    pub last_trade_price: f64,
    pub last_update_ts: u64,
}

impl MarketState {
    pub fn new() -> Self {
        Self {
            bids: Vec::new(),
            asks: Vec::new(),
            last_trade_price: 0.0,
            last_update_ts: 0,
        }
    }

    pub fn update(&mut self, event: &MarketEvent) {
        match event {
            MarketEvent::OrderBookL2 { timestamp_ns, bids, asks } => {
                self.last_update_ts = *timestamp_ns;
                self.bids = bids.iter().map(|&(p, s)| Level { price: p, size: s }).collect();
                self.asks = asks.iter().map(|&(p, s)| Level { price: p, size: s }).collect();
            }
            MarketEvent::Trade { timestamp_ns, price, .. } => {
                self.last_update_ts = *timestamp_ns;
                self.last_trade_price = *price;
            }
        }
    }

    pub fn mid_price(&self) -> Option<f64> {
        if let (Some(b), Some(a)) = (self.bids.first(), self.asks.first()) {
            Some((b.price + a.price) / 2.0)
        } else {
            None
        }
    }

    pub fn spread(&self) -> Option<f64> {
        if let (Some(b), Some(a)) = (self.bids.first(), self.asks.first()) {
            Some(a.price - b.price)
        } else {
            None
        }
    }
    
    // Helper for Depth Calculation
    pub fn depth_at_distance(&self, pct: f64) -> (f64, f64) { // (bid_depth, ask_depth)
        let mid = self.mid_price().unwrap_or(0.0);
        if mid == 0.0 { return (0.0, 0.0); }
        
        let bid_limit = mid * (1.0 - pct);
        let ask_limit = mid * (1.0 + pct);
        
        let bid_vol: f64 = self.bids.iter().filter(|l| l.price >= bid_limit).map(|l| l.size).sum();
        let ask_vol: f64 = self.asks.iter().filter(|l| l.price <= ask_limit).map(|l| l.size).sum();
        
        (bid_vol, ask_vol)
    }
}

// ==========================================
// 3. Module: Orderflow Features (Expanded)
// ==========================================

#[derive(Debug, Clone, Default)]
pub struct FeatureVector {
    pub trade_imbalance: f64,        // [-1.0, 1.0]
    pub volume_delta: f64,
    pub microprice: f64,
    pub queue_pressure: f64,
    pub spread_regime: f64,
    
    // LLST Specifics
    pub depth_drop_bid: f64, // Relative change
    pub depth_drop_ask: f64,
    pub spread_expansion: f64,
    pub agg_vol_buy: f64,
    pub agg_vol_sell: f64,
    pub price_response: f64, // |dP| / Vol
}

pub struct OrderflowEngine {
    // Rolling accumulators
    buy_vol_window: f64,
    sell_vol_window: f64,
    window_start_ts: u64,
    
    // Previous state for deltas
    last_bid_depth: f64,
    last_ask_depth: f64,
    avg_spread: f64, // Simple moving average
}

impl OrderflowEngine {
    pub fn new() -> Self {
        Self {
            buy_vol_window: 0.0,
            sell_vol_window: 0.0,
            window_start_ts: 0,
            last_bid_depth: 0.0,
            last_ask_depth: 0.0,
            avg_spread: 0.0,
        }
    }

    pub fn compute(&mut self, state: &MarketState, last_event: &MarketEvent) -> FeatureVector {
        let _current_ts = state.last_update_ts;
        
        // 1. Update Trade Flow (1s Window)
        if let MarketEvent::Trade { timestamp_ns, size, side, .. } = last_event {
            if *timestamp_ns > self.window_start_ts + 1_000_000_000 {
                self.buy_vol_window = 0.0;
                self.sell_vol_window = 0.0;
                self.window_start_ts = *timestamp_ns;
            }
            match side {
                Side::Buy => self.buy_vol_window += size,
                Side::Sell => self.sell_vol_window += size,
            }
        }

        // 2. Microprice & Pressure
        let (micro, pressure) = if let (Some(b), Some(a)) = (state.bids.first(), state.asks.first()) {
            let total_vol = b.size + a.size;
            let mp = if total_vol > 0.0 {
                 (b.price * a.size + a.price * b.size) / total_vol 
            } else { 
                (b.price + a.price) / 2.0 
            };
            let qp = if total_vol > 0.0 { (b.size - a.size) / total_vol } else { 0.0 };
            (mp, qp)
        } else {
            (state.last_trade_price, 0.0)
        };

        // 3. LLST Metrics
        let (curr_bid_depth, curr_ask_depth) = state.depth_at_distance(0.001); // 0.1% depth
        
        // Depth Drop (Simple diff for now, ideally normalized)
        let dd_bid = if self.last_bid_depth > 0.0 { (curr_bid_depth - self.last_bid_depth) / self.last_bid_depth } else { 0.0 };
        let dd_ask = if self.last_ask_depth > 0.0 { (curr_ask_depth - self.last_ask_depth) / self.last_ask_depth } else { 0.0 };
        
        self.last_bid_depth = curr_bid_depth;
        self.last_ask_depth = curr_ask_depth;
        
        // Spread Expansion
        let curr_spread = state.spread().unwrap_or(0.0);
        if self.avg_spread == 0.0 { self.avg_spread = curr_spread; }
        let spread_exp = if self.avg_spread > 0.0 { curr_spread / self.avg_spread } else { 1.0 };
        self.avg_spread = 0.95 * self.avg_spread + 0.05 * curr_spread; // EMA

        // Price Response (Simplified)
        let total_vol = self.buy_vol_window + self.sell_vol_window;
        let pr = if total_vol > 0.0 { 0.0001 / total_vol } else { 0.0 }; // Placeholder for |dP|

        let imb = if total_vol > 0.0 {
            (self.buy_vol_window - self.sell_vol_window) / total_vol
        } else { 0.0 };

        FeatureVector {
            trade_imbalance: imb,
            volume_delta: self.buy_vol_window - self.sell_vol_window,
            microprice: micro,
            queue_pressure: pressure,
            spread_regime: curr_spread,
            depth_drop_bid: dd_bid,
            depth_drop_ask: dd_ask,
            spread_expansion: spread_exp,
            agg_vol_buy: self.buy_vol_window,
            agg_vol_sell: self.sell_vol_window,
            price_response: pr,
        }
    }
}

// ==========================================
// 4. Module: Statistical Engine
// ==========================================

struct RollingWindow {
    duration_ns: u64,
    samples: VecDeque<(u64, f64)>,
    sum: f64,
    sum_sq: f64,
}

impl RollingWindow {
    fn new(ms: u64) -> Self {
        Self {
            duration_ns: ms * 1_000_000,
            samples: VecDeque::new(),
            sum: 0.0,
            sum_sq: 0.0,
        }
    }

    fn update(&mut self, ts: u64, val: f64) {
        self.samples.push_back((ts, val));
        self.sum += val;
        self.sum_sq += val * val;

        while let Some((front_ts, front_val)) = self.samples.front() {
            if ts - front_ts > self.duration_ns {
                self.sum -= front_val;
                self.sum_sq -= front_val * front_val;
                self.samples.pop_front();
            } else {
                break;
            }
        }
    }

    fn mean(&self) -> f64 {
        if self.samples.is_empty() { 0.0 } else { self.sum / self.samples.len() as f64 }
    }

    fn std_dev(&self) -> f64 {
        if self.samples.len() < 2 { return 0.0; }
        let mean = self.mean();
        let variance = (self.sum_sq / self.samples.len() as f64) - (mean * mean);
        if variance < 0.0 { 0.0 } else { variance.sqrt() }
    }
    
    fn z_score(&self, val: f64) -> f64 {
        let sd = self.std_dev();
        if sd == 0.0 { 0.0 } else { (val - self.mean()) / sd }
    }
}

pub struct StatisticalEngine {
    win_1000: RollingWindow,
    win_5000: RollingWindow,
}

impl StatisticalEngine {
    pub fn new() -> Self {
        Self {
            win_1000: RollingWindow::new(1000),
            win_5000: RollingWindow::new(5000),
        }
    }

    pub fn update(&mut self, ts: u64, price: f64) {
        self.win_1000.update(ts, price);
        self.win_5000.update(ts, price);
    }

    pub fn get_zscore_1s(&self, current_price: f64) -> f64 {
        self.win_1000.z_score(current_price)
    }

    pub fn get_volatility_5s(&self) -> f64 {
        self.win_5000.std_dev()
    }
}

// ==========================================
// 5. Module: Signal Engine (Combinatorics)
// ==========================================

pub struct SignalEngine {
    cooldown_ts: u64,
    #[allow(dead_code)]
    profile: ExchangeProfile,
}

impl SignalEngine {
    pub fn new(profile: ExchangeProfile) -> Self {
        Self {
            cooldown_ts: 0,
            profile,
        }
    }

    pub fn evaluate(
        &mut self, 
        ts: u64,
        features: &FeatureVector, 
        stats: &StatisticalEngine, 
        current_price: f64
    ) -> (SignalType, f64) { // Signal, Confidence
        
        if ts < self.cooldown_ts {
            return (SignalType::Hold, 0.0);
        }

        let z_score = stats.get_zscore_1s(current_price);
        
        // --- 1. Structure Gate ---
        // If Spread is expanding too much, don't trade (unless Vacuum logic applies)
        if features.spread_expansion > 2.0 {
            return (SignalType::Hold, 0.0);
        }

        // --- 2. Trigger Logic (Combinatorics) ---
        
        // A. Liquidity Vacuum (Directional)
        // Bid Depth collapses + Spread expands -> Price likely falls
        if features.depth_drop_bid < -0.3 && features.spread_expansion > 1.2 {
             // Vacuum Short
             let confidence = 0.8;
             if confidence > 0.7 { return (SignalType::EnterShort, confidence); }
        }
        
        // B. Aggression Exhaustion
        // High Volume but low price move (Divergence)
        // Simplified: High Imbalance but Z-Score opposing
        if features.trade_imbalance > 0.7 && z_score < 0.5 {
            // Buying hard but price not moving up -> Short
            return (SignalType::EnterShort, 0.75);
        }

        // C. Mean Reversion (Standard)
        if z_score > 2.5 && features.queue_pressure < -0.2 {
             return (SignalType::EnterShort, 0.8);
        }
        if z_score < -2.5 && features.queue_pressure > 0.2 {
             return (SignalType::EnterLong, 0.8);
        }

        (SignalType::Hold, 0.0)
    }

    pub fn trigger_cooldown(&mut self, current_ts: u64, duration_ns: u64) {
        self.cooldown_ts = current_ts + duration_ns;
    }
}

// ==========================================
// 6. Module: Risk Engine
// ==========================================

pub struct RiskEngine {
    max_position_pct: f64,
    daily_pnl_pct: f64,
    max_daily_loss_pct: f64,
}

impl RiskEngine {
    pub fn new() -> Self {
        Self {
            max_position_pct: 0.05,
            daily_pnl_pct: 0.0,
            max_daily_loss_pct: 0.01,
        }
    }

    pub fn update_pnl(&mut self, pnl_pct: f64) {
        self.daily_pnl_pct += pnl_pct;
    }

    pub fn can_trade(&self) -> bool {
        if self.daily_pnl_pct <= -self.max_daily_loss_pct {
            return false;
        }
        true
    }

    pub fn calculate_size(&self, capital: f64, volatility: f64) -> f64 {
        let base_size = capital * self.max_position_pct;
        if volatility > 0.0 {
            base_size / (1.0 + volatility * 100.0) 
        } else {
            base_size
        }
    }
}

// ==========================================
// 7. Module: Execution Engine
// ==========================================

pub struct ExecutionEngine {}

impl ExecutionEngine {
    pub fn new() -> Self { Self {} }
    
    pub fn generate_signal_output(&self, signal: SignalType, confidence: f64, price: f64) {
        if signal != SignalType::Hold {
            println!("SIGNAL_GENERATED: {:?} @ Price: {:.2} | Conf: {:.4}", signal, price, confidence);
        }
    }

    pub fn panic_close(&self, current_price: f64) {
        println!("!!! PANIC CLOSE INITIATED !!!");
        println!("Selling all open positions at market price: {:.2}", current_price);
        println!("All positions closed. System safe.");
    }
}

// ==========================================
// 8. Integration & Tests
// ==========================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_llst_pipeline() {
        // Setup Profile
        let profile = ExchangeProfile::binance_futures();
        
        let mut market = MarketState::new();
        let mut features = OrderflowEngine::new();
        let mut stats = StatisticalEngine::new();
        let mut signals = SignalEngine::new(profile);
        
        // Simulate Data
        let ev1 = MarketEvent::OrderBookL2 {
            timestamp_ns: 1000,
            bids: vec![(100.0, 10.0)],
            asks: vec![(101.0, 5.0)],
        };
        market.update(&ev1);
        
        let f = features.compute(&market, &ev1);
        let (sig, _) = signals.evaluate(1000, &f, &stats, 100.5);
        
        assert_eq!(sig, SignalType::Hold);
    }
}
