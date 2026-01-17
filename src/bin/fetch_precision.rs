use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use serde::{Deserialize, Serialize};
use reqwest::Client;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AssetConfig {
    pub exchange_tick_size: f64,
    pub startup_steps: u32,
    pub quantity_precision: Option<u32>,
    pub tick_step: Option<f64>,
    pub adaptive_factor: f64,
    pub is_liquidity_safe: bool,
    pub max_life_sec: u32,
}

#[derive(Debug, Deserialize)]
struct ExchangeInfo {
    symbols: Vec<SymbolInfo>,
}

#[derive(Debug, Deserialize)]
struct SymbolInfo {
    symbol: String,
    filters: Vec<Filter>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "filterType")]
enum Filter {
    LOT_SIZE { stepSize: String },
    #[serde(other)]
    Other,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("🚀 Fetching Precision from Binance Futures...");

    // 1. Load Universe
    let mut file = File::open("config/universe.json")?;
    let mut content = String::new();
    file.read_to_string(&mut content)?;
    let mut universe: HashMap<String, AssetConfig> = serde_json::from_str(&content)?;

    // 2. Fetch Exchange Info
    let client = Client::new();
    let res = client.get("https://fapi.binance.com/fapi/v1/exchangeInfo").send().await?;
    let info: ExchangeInfo = res.json().await?;

    // 3. Update Universe
    let mut updates = 0;
    for s in info.symbols {
        if let Some(config) = universe.get_mut(&s.symbol) {
            for filter in s.filters {
                if let Filter::LOT_SIZE { stepSize } = filter {
                    let step: f64 = stepSize.parse()?;
                    let precision = if step == 1.0 {
                        0
                    } else if step == 0.1 {
                        1
                    } else if step == 0.01 {
                        2
                    } else if step == 0.001 {
                        3
                    } else if step == 0.0001 {
                        4
                    } else if step == 0.00001 {
                        5
                    } else {
                        // Fallback log
                        let log_step = step.log10().abs().round() as u32;
                        log_step
                    };

                    config.quantity_precision = Some(precision);
                    println!("✅ {}: Precision set to {}", s.symbol, precision);
                    updates += 1;
                }
            }
        }
    }

    // 4. Save Universe
    let json = serde_json::to_string_pretty(&universe)?;
    let mut file = File::create("config/universe.json")?;
    file.write_all(json.as_bytes())?;

    println!("✨ Done! Updated {} assets in universe.json", updates);
    Ok(())
}
