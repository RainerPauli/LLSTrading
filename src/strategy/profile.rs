// File: src/strategy/profile.rs

#[derive(Debug, Clone)]
pub struct ExchangeProfile {
    #[allow(dead_code)]
    pub name: String,
    #[allow(dead_code)]
    pub vacuum_threshold: f64,
    pub max_hold_time_ms: u64,
}

impl ExchangeProfile {
    pub fn hyperliquid() -> Self {
        Self {
            name: "HyperLiquid".to_string(),
            vacuum_threshold: 0.5, // Less strict
            max_hold_time_ms: 10_000,
        }
    }

    pub fn binance_futures() -> Self {
        Self {
            name: "BinanceFutures".to_string(),
            vacuum_threshold: 0.8, // Stricter due to noise
            max_hold_time_ms: 5_000,
        }
    }
}
