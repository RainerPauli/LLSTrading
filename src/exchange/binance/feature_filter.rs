// File: src/exchange/binance/feature_filter.rs
use std::collections::VecDeque;
use crate::common::types::{L2Snapshot, NormalizedMarketEvent};
use crate::strategy::profile::ExchangeProfile;

pub struct RollingStats {
    count: u64,
    mean: f64,
    m2: f64, // Sum of squares of differences from the current mean
}

impl RollingStats {
    pub fn new() -> Self {
        Self { count: 0, mean: 0.0, m2: 0.0 }
    }

    pub fn update(&mut self, value: f64) {
        self.count += 1;
        let delta = value - self.mean;
        self.mean += delta / self.count as f64;
        let delta2 = value - self.mean;
        self.m2 += delta * delta2;
    }

    pub fn z_score(&self, value: f64) -> f64 {
        let std = self.std_dev();
        if std == 0.0 { 0.0 } else { (value - self.mean) / std }
    }

    pub fn std_dev(&self) -> f64 {
        if self.count < 2 { return 0.0; }
        (self.m2 / (self.count - 1) as f64).sqrt()
    }
}

pub struct BinanceFeatureFilter {
    profile: ExchangeProfile,
    price_history: VecDeque<(u64, f64)>, // (timestamp, price)
    
    // Rolling Statistics for Z-Score
    spread_stats: RollingStats,
    depth_stats: RollingStats,  // Total Volume (Bid+Ask)
    volume_stats: RollingStats, // Trade Volume (approximated by snapshot diffs or just depth for now)
    velocity_stats: RollingStats,
}

impl BinanceFeatureFilter {
    pub fn new(profile: ExchangeProfile) -> Self {
        Self { 
            profile,
            price_history: VecDeque::new(),
            spread_stats: RollingStats::new(),
            depth_stats: RollingStats::new(),
            volume_stats: RollingStats::new(),
            velocity_stats: RollingStats::new(),
        }
    }

    pub fn process_snapshot(&mut self, symbol: &str, snapshot: &L2Snapshot) -> NormalizedMarketEvent {
        let now = snapshot.timestamp;
        
        // 1. Basic Metrics
        let best_bid = snapshot.bids.first().map(|x| x.0).unwrap_or(0.0);
        let best_ask = snapshot.asks.first().map(|x| x.0).unwrap_or(0.0);
        
        let spread = if best_bid > 0.0 && best_ask > 0.0 {
            best_ask - best_bid
        } else { 0.0 };

        let bid_vol: f64 = snapshot.bids.iter().take(5).map(|x| x.1).sum();
        let ask_vol: f64 = snapshot.asks.iter().take(5).map(|x| x.1).sum();
        let total_vol = bid_vol + ask_vol;
        
        let imbalance = if total_vol > 0.0 {
            bid_vol / total_vol 
        } else { 0.5 };

        let microprice = if total_vol > 0.0 {
            (best_bid * ask_vol + best_ask * bid_vol) / total_vol
        } else {
            (best_bid + best_ask) / 2.0
        };

        // 2. Update History & Calculate Volatility/Velocity
        self.price_history.push_back((now, microprice));
        while let Some(front) = self.price_history.front() {
            if now - front.0 > 60_000 { self.price_history.pop_front(); } else { break; }
        }

        let (volatility, velocity) = self.calculate_metrics();
        let atr = volatility * 2.0; 

        // 3. Update Rolling Stats
        self.spread_stats.update(spread);
        self.depth_stats.update(total_vol);
        self.velocity_stats.update(velocity.abs());

        // 4. Calculate Z-Scores
        let z_spread = self.spread_stats.z_score(spread);
        let z_depth = self.depth_stats.z_score(total_vol);
        let z_velocity = self.velocity_stats.z_score(velocity.abs());

        // 5. Signal Detection (Relative Significance)
        let mut signal = None;
        let mut confidence = 0.0;

        // 5.1 Liquidity Vacuum: Low Depth (Z < -2) AND Wide Spread (Z > 2)
        if z_depth < -2.0 && z_spread > 2.0 {
            signal = Some("VACUUM".to_string());
            confidence = ((z_depth.abs() + z_spread.abs()) / 6.0).min(1.0); // Normalize roughly
        }

        // 5.2 Stop-Run: Extreme Velocity (Z > 3)
        if z_velocity > 3.0 {
            signal = Some("STOP_RUN".to_string());
            confidence = (z_velocity / 5.0).min(1.0);
        }

        // 5.3 Imbalance Reversion: Extreme Imbalance + Low Velocity
        if (imbalance > 0.8 || imbalance < 0.2) && z_velocity < 0.0 {
             signal = Some("REVERSION".to_string());
             confidence = (imbalance - 0.5).abs() * 2.0; // 0.8 -> 0.6, 0.9 -> 0.8
        }

        NormalizedMarketEvent {
            symbol: symbol.to_string(),
            best_bid,
            best_ask,
            microprice,
            effective_spread: spread,
            imbalance,
            timestamp: now,
            volatility,
            atr,
            velocity,
            signal,
            confidence, // New field
        }
    }

    fn calculate_metrics(&self) -> (f64, f64) {
        if self.price_history.len() < 10 {
            return (0.0, 0.0);
        }

        let prices: Vec<f64> = self.price_history.iter().map(|x| x.1).collect();
        let n = prices.len() as f64;
        let mean = prices.iter().sum::<f64>() / n;
        let variance = prices.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
        let volatility = variance.sqrt();

        // Velocity: Change over last 1s
        let velocity = if let Some(last) = self.price_history.back() {
            if let Some(prev) = self.price_history.iter().rev().find(|x| last.0 - x.0 >= 1000) {
                last.1 - prev.1
            } else { 0.0 }
        } else { 0.0 };

        (volatility, velocity)
    }
}
