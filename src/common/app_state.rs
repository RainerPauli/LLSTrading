// File: src/core/app_state.rs
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Debug)]
pub struct MarketStatus {
    pub price: f64,
    pub spread: f64,
    pub imbalance: f64,
    pub volatility: f64,
    pub atr: f64,
    pub velocity: f64,
    pub signal: String,
    pub confidence: f64,
    pub position_active: bool,
    pub pnl_pct: f64,
}

impl MarketStatus {
    pub fn new() -> Self {
        Self {
            price: 0.0, spread: 0.0, imbalance: 0.5,
            volatility: 0.0, atr: 0.0, velocity: 0.0, signal: "-".to_string(), confidence: 0.0,
            position_active: false, pnl_pct: 0.0,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct GlobalStats {
    pub total_pnl_usdt: f64,
    pub trades_count: usize,
    pub wins: usize,
    pub max_drawdown: f64,
    pub wallet_balance: f64,
    pub available_balance: f64,
    #[allow(dead_code)]
    pub peak_pnl: f64,
}

pub struct AppState {
    pub markets: HashMap<String, MarketStatus>, // Multi-Asset Map
    pub logs: VecDeque<String>,
    pub stats: GlobalStats,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            markets: HashMap::new(),
            logs: vec!["System Initialized. Waiting for Market Data...".to_string()].into(),
            stats: GlobalStats::default(),
        }
    }

    pub fn register_asset(&mut self, symbol: &str) {
        self.markets.insert(symbol.to_string(), MarketStatus::new());
    }

    pub fn update_market(&mut self, symbol: &str, price: f64, spread: f64, imb: f64, vol: f64, atr: f64, vel: f64, sig: Option<String>, conf: f64) {
        if let Some(m) = self.markets.get_mut(symbol) {
            m.price = price;
            m.spread = spread;
            m.imbalance = imb;
            m.volatility = vol;
            m.atr = atr;
            m.velocity = vel;
            m.signal = sig.unwrap_or("-".to_string());
            m.confidence = conf;
        }
    }

    #[allow(dead_code)]
    pub fn update_position(&mut self, symbol: &str, active: bool, pnl: f64) {
        if let Some(m) = self.markets.get_mut(symbol) {
            m.position_active = active;
            m.pnl_pct = pnl;
        }
    }

    #[allow(dead_code)]
    pub fn record_trade(&mut self, pnl_usd: f64) {
        self.stats.trades_count += 1;
        self.stats.total_pnl_usdt += pnl_usd;
        if pnl_usd > 0.0 {
            self.stats.wins += 1;
        }
        
        // Drawdown calc
        if self.stats.total_pnl_usdt > self.stats.peak_pnl {
            self.stats.peak_pnl = self.stats.total_pnl_usdt;
        }
        let current_dd = self.stats.peak_pnl - self.stats.total_pnl_usdt;
        if current_dd > self.stats.max_drawdown {
            self.stats.max_drawdown = current_dd;
        }
    }

    #[allow(dead_code)]
    pub fn log(&mut self, msg: String) {
        let now = chrono::Local::now().format("%H:%M:%S").to_string();
        if self.logs.len() >= 50 { self.logs.pop_front(); }
        self.logs.push_back(format!("[{}] {}", now, msg));
    }
}
