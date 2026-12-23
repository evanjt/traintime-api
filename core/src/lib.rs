//! Runtime-agnostic types and parsers shared by the Cloudflare Worker and the
//! native server.
//!
//! Nothing here may reach for a clock, the network, or the filesystem. That is
//! enforced by the dependency list in Cargo.toml (serde, serde_json, regex),
//! which is what keeps this crate compiling for wasm32-unknown-unknown.

pub mod auth;
pub mod cache;
pub mod error;
pub mod favourites;
pub mod formation;
pub mod geo;
pub mod nsw;
pub mod ojp;
pub mod ptv;
pub mod region;
pub mod reqlog;
pub mod stations;
pub mod upstream;

pub use auth::ApiKeys;
pub use cache::{
    classify, departures_body, departures_on_failure, departures_stale_window_secs, mark_stale, serves_while_revalidating, stale_max_age_secs, stale_opt_in, CachedPayload, Freshness,
    StaleDepartures, DEPARTURES_STALE_MAX_AGE_SECS, STALE_MAX_AGE_SECS,
};
pub use error::CoreError;
pub use favourites::{parse_favourites, partition_favourites};
pub use formation::{
    extract_train_number, operator_ref_to_evu, parse_formation_response,
    parse_formation_short_string, FormationError, FormationResult, Wagon, FORMATION_ENDPOINT,
};
pub use geo::{bounding_box, haversine_distance, MAX_DISTANCE, MAX_PER_MODE};
pub use region::{region_for_point, region_for_station_id, visible_in_nearby, Bounds, Region, Source, NEW_SOUTH_WALES, REGIONS, VICTORIA};
pub use reqlog::{format_line, route_template, CacheStatus};
pub use ojp::{
    build_stop_event_request_xml, drop_departed, journey_id, parse_stop_events, FlatDeparture, OJP_ENDPOINT,
};
pub use stations::{default_station_id, group_nearby, ModeGroups, NearbyStation, Station};
pub use upstream::{ErrorResponse, UpstreamError, RETRY_AFTER_SECS, UPSTREAM_UNAVAILABLE};
