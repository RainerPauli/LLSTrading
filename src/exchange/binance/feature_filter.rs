// File: src/exchange/binance/feature_filter.rs
use crate::common::types::{L2Snapshot, NormalizedMarketEvent};
use crate::strategy::profile::ExchangeProfile;

pub struct BinanceFeatureFilter {
    #[allow(dead_code)]
    profile: ExchangeProfile,
}

impl BinanceFeatureFilter {
    pub fn new(profile: ExchangeProfile) -> Self {
        Self { profile }
    }

    pub fn process_snapshot(&self, symbol: &str, snapshot: &L2Snapshot) -> NormalizedMarketEvent {
        // Basic implementation: Calculate spread and imbalance
        // In a real scenario, this would filter "spoofing" orders
        
        let best_bid = snapshot.bids.first().map(|x| x.0).unwrap_or(0.0);
        let best_ask = snapshot.asks.first().map(|x| x.0).unwrap_or(0.0);
        
        let spread = if best_bid > 0.0 && best_ask > 0.0 {
            best_ask - best_bid
        } else {
            0.0
        };

        let bid_vol: f64 = snapshot.bids.iter().take(5).map(|x| x.1).sum();
        let ask_vol: f64 = snapshot.asks.iter().take(5).map(|x| x.1).sum();
        let total_vol = bid_vol + ask_vol;
        
        let imbalance = if total_vol > 0.0 {
            bid_vol / total_vol // 0.0 = Full Sell Pressure, 1.0 = Full Buy Pressure
        } else {
            0.5
        };

        let microprice = if total_vol > 0.0 {
            (best_bid * ask_vol + best_ask * bid_vol) / total_vol
        } else {
            (best_bid + best_ask) / 2.0
        };

        NormalizedMarketEvent {
            symbol: symbol.to_string(),
            best_bid,
            best_ask,
            microprice,
            effective_spread: spread, // Placeholder for "Effective" logic
            imbalance,
            timestamp: snapshot.timestamp,
        }
    }
}
