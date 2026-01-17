// File: src/core/universe.rs
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use serde::Deserialize;

#[derive(Debug, Deserialize, Clone)]
#[allow(dead_code)]
pub struct AssetConfig {
    pub exchange_tick_size: f64,
    pub startup_steps: u32,
    pub quantity_precision: Option<u32>, // Added for Binance precision
    pub tick_step: Option<f64>, // Nullable in JSON
    pub adaptive_factor: f64,
    pub is_liquidity_safe: bool,
    pub max_life_sec: u32,
}

#[allow(dead_code)]
pub struct Universe;

impl Universe {
    #[allow(dead_code)]
    pub fn load() -> HashMap<String, AssetConfig> {
        let mut file = File::open("config/universe.json").expect("Failed to open universe.json");
        let mut content = String::new();
        file.read_to_string(&mut content).expect("Failed to read universe.json");
        
        serde_json::from_str(&content).expect("Failed to parse universe.json")
    }
}
