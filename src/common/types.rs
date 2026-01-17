// File: src/core/types.rs
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Order {
    pub symbol: String,
    pub side: Side,
    pub price: Option<f64>, // None = Market
    pub size: f64,
    pub reduce_only: bool,
    pub timestamp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Trade {
    pub price: f64,
    pub size: f64,
    pub side: Side,
    pub timestamp: u64,
}

// Der rohe Snapshot vom Exchange (noch ungefiltert)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct L2Snapshot {
    pub bids: Vec<(f64, f64)>, // Price, Size
    pub asks: Vec<(f64, f64)>,
    pub timestamp: u64,
}

// Das bereinigte Event für unsere Engine (nach dem Filter)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedMarketEvent {
    pub symbol: String,
    pub best_bid: f64,
    pub best_ask: f64,
    pub microprice: f64,
    pub effective_spread: f64, // WICHTIG: Bereinigter Spread
    pub imbalance: f64,
    pub timestamp: u64,
}
