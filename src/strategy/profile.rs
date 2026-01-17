// File: src/strategy/profile.rs

#[derive(Debug, Clone)]
pub struct ExchangeProfile {
    #[allow(dead_code)]
    pub name: String,
    pub vacuum_threshold: f64,
    pub max_hold_time_ms: u64,
    // New Parameters
    pub setup_ttl: u64,       // 500-1500ms
    pub cooldown_ms: u64,     // 3000-10000ms
    pub slippage_max: f64,    // Max allowed spread/slippage
}

impl ExchangeProfile {
    pub fn hyperliquid() -> Self {
        Self {
            name: "HyperLiquid".to_string(),
            vacuum_threshold: 0.5,
            max_hold_time_ms: 10_000,
            setup_ttl: 2000,
            cooldown_ms: 1000,
            slippage_max: 0.001,
        }
    }

    pub fn binance_futures() -> Self {
        Self {
            name: "BinanceFutures".to_string(),
            vacuum_threshold: 0.8,
            max_hold_time_ms: 30_000, // 30s max
            setup_ttl: 1000,          // 1s TTL
            cooldown_ms: 5000,        // 5s Cooldown
            slippage_max: 0.002,      // Relaxed to 0.2% to allow execution
        }
    }
}
