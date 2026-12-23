use wasm_bindgen::JsValue;
use worker::console_log;

use crate::upstream::{request_failed, timed};
use traintime_core::nsw::{authorization, parse_departures, request, Hold};
use traintime_core::ojp::FlatDeparture;
use traintime_core::UpstreamError;

/// Lives as long as the isolate, so a refused key stops the calls of every
/// request it serves.
static HOLD: Hold = Hold::new();

/// Same parser as the OJP path, for the same reason.
fn iso_to_ms(iso: &str) -> f64 {
    js_sys::Date::new(&JsValue::from_str(iso)).get_time()
}

fn now_ms() -> u64 {
    js_sys::Date::now() as u64
}

/// One call for the station's stop and mode. Nothing is asked while the hold
/// from a refused key or rate limit lasts.
pub async fn fetch_departures(
    endpoint: &str,
    key: Option<&str>,
    local_id: &str,
    limit: u32,
) -> Result<Vec<FlatDeparture>, UpstreamError> {
    let auth = authorization(key.map(str::to_string))?;
    let url = request(endpoint, local_id)?;
    HOLD.check(now_ms())?;

    let start = now_ms();
    let headers = worker::Headers::new();
    headers.set("User-Agent", "traintime/1.0").map_err(request_failed)?;
    headers.set("Authorization", &auth).map_err(request_failed)?;
    let mut init = worker::RequestInit::new();
    init.with_method(worker::Method::Get).with_headers(headers);
    let req = worker::Request::new_with_init(&url, &init).map_err(request_failed)?;

    let mut resp = timed(worker::Fetch::Request(req).send()).await?;
    let status = resp.status_code();
    HOLD.note(status, now_ms());
    // The upstream names what it refused in this header. The key is never logged.
    let detail = resp.headers().get("X-Error-Detail").ok().flatten().unwrap_or_default();
    let body = resp.text().await;
    console_log!("NSW {} {} {}ms {}", local_id, status, now_ms() - start, detail);
    UpstreamError::check_status(status)?;
    let mut rows = parse_departures(&body.map_err(request_failed)?, iso_to_ms)?;
    rows.truncate(limit as usize);
    Ok(rows)
}
