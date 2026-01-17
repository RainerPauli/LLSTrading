// File: src/exchange/binance/binance_futures_connector.rs

use std::error::Error;
use log::{info, error};
use reqwest::Client;
use std::time::Duration;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use hex;

#[derive(Clone)]
pub struct BinanceFuturesConnector {
    api_key: String,
    api_secret: String,
    client: Client,
    base_url: String,
}

impl BinanceFuturesConnector {
    pub fn new(api_key: String, api_secret: String, testnet: bool) -> Self {
        let base_url = if testnet {
            "https://testnet.binancefuture.com".to_string()
        } else {
            "https://fapi.binance.com".to_string()
        };
        
        info!("🔌 Futures Connector initialized. Target: {}", base_url);
        
        BinanceFuturesConnector {
            api_key, 
            api_secret, 
            client: Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap_or_else(|_| Client::new()), 
            base_url,
        }
    }

    fn sign(&self, query: &str) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(self.api_secret.as_bytes())
            .expect("HMAC error");
        mac.update(query.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    pub async fn place_market_order(&self, symbol: &str, side: &str, qty: String, reduce_only: bool) -> Result<String, Box<dyn Error + Send + Sync>> {
        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis();
        let reduce_str = if reduce_only { "true" } else { "false" };
        
        // Query String bauen
        let query = format!("symbol={}&side={}&type=MARKET&quantity={}&reduceOnly={}&timestamp={}", 
            symbol, side.to_uppercase(), qty, reduce_str, timestamp);
        
        // Signieren (Hier werden die Keys genutzt!)
        let signature = self.sign(&query);
        let url = format!("{}/fapi/v1/order?{}&signature={}", self.base_url, query, signature);
        
        // info!("📤 SENDING ORDER: {} {} Qty: {}", side, symbol, qty);
        
        let res = self.client.post(&url)
            .header("X-MBX-APIKEY", &self.api_key)
            .send()
            .await?;
            
        let status = res.status();
        let txt = res.text().await?;

        if status.is_success() {
            // info!("✅ BINANCE RESPONSE: {}", txt); // Too verbose
            let json: serde_json::Value = serde_json::from_str(&txt)?;
            if let Some(id) = json["orderId"].as_u64() {
                // info!("✅ ORDER ACCEPTED: ID {}", id);
                return Ok(id.to_string());
            }
        } else {
            error!("❌ BINANCE API ERROR ({}): {}", status, txt);
        }
        Err(format!("Binance Error: {}", txt).into())
    }

    pub async fn fetch_account_info(&self) -> Result<crate::common::types::BinanceAccountInfo, Box<dyn Error + Send + Sync>> {
        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis();
        let query = format!("timestamp={}", timestamp);
        let signature = self.sign(&query);
        let url = format!("{}/fapi/v2/account?{}&signature={}", self.base_url, query, signature);

        let res = self.client.get(&url)
            .header("X-MBX-APIKEY", &self.api_key)
            .send()
            .await?;

        let txt = res.text().await?;
        // info!("Account Info: {}", txt); // Debug
        match serde_json::from_str::<crate::common::types::BinanceAccountInfo>(&txt) {
            Ok(info) => Ok(info),
            Err(e) => {
                error!("❌ JSON Parse Error: {} | Raw: {}", e, txt);
                Err(Box::new(e))
            }
        }
    }
}
