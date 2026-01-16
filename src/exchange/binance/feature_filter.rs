// File: src/exchange/binance/feature_filter.rs
use crate::core::types::{L2Snapshot, NormalizedMarketEvent};
use crate::strategy::profile::ExchangeProfile;

pub struct BinanceFeatureFilter {
    profile: ExchangeProfile,
}

impl BinanceFeatureFilter {
    pub fn new(profile: ExchangeProfile) -> Self {
        Self { profile }
    }

    /// Der Kern-Filter: Ignoriert Spoofing und berechnet "echten" Spread
    pub fn process_snapshot(&self, symbol: &str, snapshot: &L2Snapshot) -> NormalizedMarketEvent {
        let min_val = self.profile.min_effective_depth_usd;

        // 1. Filter: Entferne irrelevante Orders (Spoofing / Dust)
        let valid_bids: Vec<(f64, f64)> = snapshot.bids.iter()
            .filter(|(p, s)| (*p * *s) >= min_val) // Nur Orders mit Substanz
            .cloned()
            .collect();

        let valid_asks: Vec<(f64, f64)> = snapshot.asks.iter()
            .filter(|(p, s)| (*p * *s) >= min_val)
            .cloned()
            .collect();

        // 2. Berechne "Effective BBO" (Best Bid/Ask, der zählt)
        let effective_bid = valid_bids.first().map(|(p, _)| *p).unwrap_or(0.0);
        let effective_ask = valid_asks.first().map(|(p, _)| *p).unwrap_or(0.0);

        // Fallback, falls Filter alles gelöscht hat (passiert bei extremem Thin Book)
        let final_bid = if effective_bid > 0.0 { effective_bid } else { snapshot.bids.first().map(|(p,_)|*p).unwrap_or(0.0) };
        let final_ask = if effective_ask > 0.0 { effective_ask } else { snapshot.asks.first().map(|(p,_)|*p).unwrap_or(0.0) };

        // 3. Imbalance Calculation (Weighted)
        let bid_depth: f64 = valid_bids.iter().take(5).map(|(_, s)| *s).sum();
        let ask_depth: f64 = valid_asks.iter().take(5).map(|(_, s)| *s).sum();
        let total_depth = bid_depth + ask_depth;
        
        let imbalance = if total_depth > 0.0 {
            bid_depth / total_depth 
        } else {
            0.5
        };

        // 4. Microprice (Volume Weighted)
        let microprice = if total_depth > 0.0 {
            (final_bid * ask_depth + final_ask * bid_depth) / total_depth
        } else {
            (final_bid + final_ask) / 2.0
        };

        NormalizedMarketEvent {
            symbol: symbol.to_string(),
            best_bid: final_bid,
            best_ask: final_ask,
            effective_spread: final_ask - final_bid,
            microprice,
            imbalance,
            timestamp: snapshot.timestamp,
        }
    }
}
