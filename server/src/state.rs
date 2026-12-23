use std::sync::Arc;

use traintime_core::{ApiKeys, FormationError, UpstreamError};

use crate::cache::Cache;
use crate::fetch::Inflight;
use crate::stations::Stations;

#[derive(Clone)]
pub struct AppState {
    pub cache: Cache,
    pub inflight: Inflight<UpstreamError>,
    pub formation_inflight: Inflight<FormationError>,
    pub db: Arc<Stations>,
    /// Shared so connections to the OJP gateway are pooled. Rebuilding this per
    /// request would add a TLS handshake to every cold departure fetch.
    pub http: reqwest::Client,
    /// OJP_ENDPOINT override. Load tests point it at a stub so a run never
    /// counts against SBB's per-key quota.
    pub ojp_endpoint: String,
    pub ojp_api_key: String,
    pub formation_api_key: String,
    /// FORMATION_ENDPOINT override, for the same reason as OJP_ENDPOINT.
    pub formation_endpoint: String,
    /// PTV_ENDPOINT override, for the same reason as OJP_ENDPOINT.
    pub ptv_endpoint: String,
    /// PTV_DEVID and PTV_KEY. Unset, Victorian stations answer 503.
    pub ptv_devid: Option<String>,
    pub ptv_key: Option<String>,
    /// NSW_ENDPOINT override, for the same reason as OJP_ENDPOINT.
    pub nsw_endpoint: String,
    /// NSW_API_KEY. Unset, Sydney stations answer 503.
    pub nsw_key: Option<String>,
    /// Shared by every request, so a refused key stops all NSW calls at once.
    pub nsw_hold: Arc<traintime_core::nsw::Hold>,
    pub cache_ttl: u64,
    pub api_keys: Arc<ApiKeys>,
    /// Unix seconds now. Rows past their time are dropped against it.
    pub now: fn() -> i64,
}

pub fn unix_now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[cfg(test)]
impl AppState {
    /// No stations and one API key, with OJP at `ojp_endpoint`.
    pub fn for_test(ojp_endpoint: &str) -> Self {
        AppState {
            cache: Cache::default(),
            inflight: Inflight::default(),
            formation_inflight: Inflight::default(),
            db: Arc::new(Stations::from_rows(Vec::new())),
            http: reqwest::Client::new(),
            ojp_endpoint: ojp_endpoint.to_string(),
            ojp_api_key: "key".to_string(),
            formation_api_key: "key".to_string(),
            formation_endpoint: "http://127.0.0.1:9".to_string(),
            ptv_endpoint: "http://127.0.0.1:9".to_string(),
            ptv_devid: None,
            ptv_key: None,
            nsw_endpoint: "http://127.0.0.1:9".to_string(),
            nsw_key: None,
            nsw_hold: Arc::default(),
            cache_ttl: 60,
            api_keys: Arc::new(ApiKeys::parse(Some("test-key"), None).unwrap()),
            // The epoch, so recorded fixtures are never past their time.
            now: || 0,
        }
    }

    pub fn with_clock(mut self, now: fn() -> i64) -> Self {
        self.now = now;
        self
    }

    pub fn with_ptv(mut self, endpoint: &str, devid: &str, key: &str) -> Self {
        self.ptv_endpoint = endpoint.to_string();
        self.ptv_devid = Some(devid.to_string());
        self.ptv_key = Some(key.to_string());
        self
    }

    pub fn with_nsw(mut self, endpoint: &str, key: &str) -> Self {
        self.nsw_endpoint = endpoint.to_string();
        self.nsw_key = Some(key.to_string());
        self
    }

    pub fn with_formation(mut self, endpoint: &str) -> Self {
        self.formation_endpoint = endpoint.to_string();
        self
    }

    pub fn with_stations(mut self, rows: Vec<traintime_core::stations::Station>) -> Self {
        self.db = Arc::new(Stations::from_rows(rows));
        self
    }
}
