// File: src/strategy/profile.rs

#[derive(Debug, Clone)]
pub struct ExchangeProfile {
    pub name: String,
    
    // Feature Parameter
    pub vacuum_threshold: f64,      // Wie stark muss Tiefe fallen für Signal?
    pub min_effective_depth_usd: f64, // Ignoriere Orders unter diesem Wert (Noise Filter)
    pub whale_trade_threshold_usd: f64, // Nur Trades über diesem Wert zählen für Exhaustion
    
    // Execution Parameter
    pub max_hold_time_ms: u64,
    pub stop_loss_sigma: f64,
}

impl ExchangeProfile {
    pub fn hyperliquid() -> Self {
        Self {
            name: "HyperLiquid".to_string(),
            vacuum_threshold: 0.20,      // 20% Drop reicht bei echtem Orderbuch
            min_effective_depth_usd: 0.0, // Alles zählt
            whale_trade_threshold_usd: 0.0, // Jeder Trade zählt
            max_hold_time_ms: 1500,       // Fail Fast
            stop_loss_sigma: 1.2,
        }
    }

    pub fn binance_futures() -> Self {
        Self {
            name: "BinanceFutures".to_string(),
            vacuum_threshold: 0.005,       // 0.5% - extremely sensitive
            min_effective_depth_usd: 100.0, // Count almost everything
            whale_trade_threshold_usd: 100.0, // Count small trades
            max_hold_time_ms: 30_000,     // Längere Haltezeit erlaubt
            stop_loss_sigma: 1.8,         // Weiterer Stop
        }
    }
}
