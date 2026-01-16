// File: src/execution/state.rs

#[derive(Debug, Clone, PartialEq)]
pub enum TradeStatus {
    Flat,
    InPosition {
        symbol: String,
        side: String, // "BUY" or "SELL"
        entry_price: f64,
        size: f64,
        entry_time: u64,
    },
    Cooldown {
        until: u64,
    },
}

pub struct ExecutionState {
    pub status: TradeStatus,
    pub pnl_history: Vec<f64>,
}

impl ExecutionState {
    pub fn new() -> Self {
        Self {
            status: TradeStatus::Flat,
            pnl_history: Vec::new(),
        }
    }
}
