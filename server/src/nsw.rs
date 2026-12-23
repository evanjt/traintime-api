use traintime_core::nsw::{authorization, parse_departures, request, Hold};
use traintime_core::ojp::FlatDeparture;
use traintime_core::UpstreamError;

use crate::ojp::{iso_to_ms, request_error};

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// One call for the station's stop and mode. Nothing is asked while the hold
/// from a refused key or rate limit lasts.
pub async fn fetch_departures(
    http: &reqwest::Client,
    endpoint: &str,
    key: Option<&str>,
    hold: &Hold,
    local_id: &str,
    limit: u32,
) -> Result<Vec<FlatDeparture>, UpstreamError> {
    let auth = authorization(key.map(str::to_string))?;
    let url = request(endpoint, local_id)?;
    hold.check(now_ms())?;

    let start = std::time::Instant::now();
    let resp = http.get(&url).header("Authorization", auth).send().await.map_err(request_error)?;
    let status = resp.status().as_u16();
    hold.note(status, now_ms());
    // The upstream names what it refused in this header. The key is never logged.
    let detail = resp.headers().get("X-Error-Detail").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let body = resp.text().await;
    println!("NSW {local_id} {status} {}ms {detail}", start.elapsed().as_millis());
    UpstreamError::check_status(status)?;
    let mut rows = parse_departures(&body.map_err(request_error)?, iso_to_ms)?;
    rows.truncate(limit as usize);
    Ok(rows)
}
