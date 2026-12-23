use traintime_core::ojp::FlatDeparture;
use traintime_core::ptv::requests;
use traintime_core::region::{Region, Source};
use traintime_core::{serves_while_revalidating, UpstreamError};

use crate::fetch::Fetched;
use crate::state::AppState;

/// A station's list from the cache, fetched in the request when missing, or
/// for a source that allows it, answered stale while it is fetched again.
pub async fn station_list(
    state: &AppState,
    region: &'static Region,
    id: &str,
    key: &str,
    limit: u32,
) -> Fetched<UpstreamError> {
    let (st, id) = (state.clone(), id.to_string());
    state
        .inflight
        .cached_or_refreshing(
            &state.cache,
            key,
            state.cache_ttl,
            |age| serves_while_revalidating(region.source, age),
            move || async move {
                let deps = fetch_departures_for(&st, region, &id, limit).await?;
                Ok(serde_json::to_string(&deps).unwrap_or_default())
            },
        )
        .await
}

/// Departures for a station from its region's source.
pub async fn fetch_departures_for(
    state: &AppState,
    region: &Region,
    stop_ref: &str,
    limit: u32,
) -> Result<Vec<FlatDeparture>, UpstreamError> {
    match region.source {
        Source::Ojp => {
            crate::ojp::fetch_departures(&state.http, &state.ojp_endpoint, &state.ojp_api_key, stop_ref, limit)
                .await
        }
        Source::Ptv => {
            let local_id = region.local_id(stop_ref);
            let asked = match state.db.station(stop_ref) {
                Some(s) => requests(local_id, &s.mode, s.route_types.as_deref(), s.stop_ids.as_deref()),
                None => requests(local_id, "train", None, None),
            };
            crate::ptv::fetch_departures(
                &state.http,
                &state.ptv_endpoint,
                state.ptv_devid.as_deref(),
                state.ptv_key.as_deref(),
                &asked,
                limit,
            )
            .await
        }
        Source::Nsw => {
            crate::nsw::fetch_departures(
                &state.http,
                &state.nsw_endpoint,
                state.nsw_key.as_deref(),
                &state.nsw_hold,
                region.local_id(stop_ref),
                limit,
            )
            .await
        }
    }
}
