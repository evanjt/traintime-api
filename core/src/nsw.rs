//! Transport for NSW departure monitor, the departures source for Sydney. A
//! station is one stop id and one mode, asked in one call with every other
//! class of service excluded upstream.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Deserialize;

use crate::ojp::{journey_id, FlatDeparture};
use crate::upstream::UpstreamError;

pub const NSW_ENDPOINT: &str = "https://api.transport.nsw.gov.au";

const TRAIN: u8 = 1;
const METRO: u8 = 2;
const LIGHT_RAIL: u8 = 4;
const BUS: u8 = 5;
const FERRY: u8 = 9;

/// Every class the monitor can be told to exclude. Coach and school bus are
/// left out of every board.
const EXCLUDABLE: [u8; 7] = [1, 2, 4, 5, 7, 9, 11];

/// The monitor answers "no serving lines found" for a stop with nothing of the
/// asked classes in its window, which is an empty board, not a failure.
const NO_SERVING_LINES: i64 = -4050;

/// Classes and upstream `limit` per mode. Each limit covers at least 20 minutes
/// at the busiest stop measured at a weekday peak. Rail replies carry long
/// service alerts, so rail asks for the fewest rows per minute of board.
fn mode_spec(mode: &str) -> Option<(&'static [u8], u32)> {
    match mode {
        "train" => Some((&[TRAIN, METRO], 80)),
        "bus" => Some((&[BUS], 150)),
        "tram" => Some((&[LIGHT_RAIL], 40)),
        "special" => Some((&[FERRY], 40)),
        _ => None,
    }
}

/// A local station id is `<stop>-<mode>`, the stop being digits with an
/// optional leading `G`. Anything else is refused before a call.
pub fn parse_local_id(local: &str) -> Option<(&str, &str)> {
    let (stop, mode) = local.split_once('-')?;
    let digits = stop.strip_prefix('G').unwrap_or(stop);
    let valid_stop = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    (valid_stop && mode_spec(mode).is_some()).then_some((stop, mode))
}

/// The departure monitor URL for one stop and mode. `departureMonitorMacro`
/// stays out because it pins the reply to 40 rows whatever `limit` asks.
pub fn departures_url(endpoint: &str, stop: &str, mode: &str) -> Option<String> {
    let (classes, limit) = mode_spec(mode)?;
    let mut url = format!(
        "{}/v1/tp/departure_mon?outputFormat=rapidJSON&coordOutputFormat=EPSG:4326&type_dm=stop\
         &mode=direct&TfNSWDM=true&name_dm={stop}&limit={limit}&excludedMeans=checkbox",
        endpoint.trim_end_matches('/')
    );
    for class in EXCLUDABLE.iter().filter(|c| !classes.contains(c)) {
        url.push_str(&format!("&exclMOT_{class}=1"));
    }
    Some(url)
}

/// The `Authorization` header value from `NSW_API_KEY`. Without it a Sydney
/// station answers 503 like any upstream outage.
pub fn authorization(key: Option<String>) -> Result<String, UpstreamError> {
    match key.filter(|k| !k.is_empty()) {
        Some(key) => Ok(format!("apikey {key}")),
        None => Err(UpstreamError::Unreachable("NSW_API_KEY not set".into())),
    }
}

/// The URL for a local station id, refused before any call unless it is a stop
/// and a known mode.
pub fn request(endpoint: &str, local_id: &str) -> Result<String, UpstreamError> {
    parse_local_id(local_id)
        .and_then(|(stop, mode)| departures_url(endpoint, stop, mode))
        .ok_or_else(|| UpstreamError::Unparseable(format!("not an NSW station id: {local_id}")))
}

/// How long every NSW call waits after the key is refused or rate limited.
/// Asking again at once spends the quota and keeps the limit in place.
pub const HOLD_MS: u64 = 60_000;

/// The time NSW calls may resume, shared by every request a process serves.
#[derive(Debug, Default)]
pub struct Hold(AtomicU64);

impl Hold {
    /// No hold, for a process-wide static.
    pub const fn new() -> Self {
        Hold(AtomicU64::new(0))
    }

    /// An outage while held, so no call is made.
    pub fn check(&self, now_ms: u64) -> Result<(), UpstreamError> {
        if now_ms < self.0.load(Ordering::Relaxed) {
            Err(UpstreamError::Unreachable("NSW calls held after a refused key or rate limit".into()))
        } else {
            Ok(())
        }
    }

    /// Records an answer's status, holding calls after 401, 403 or 429.
    pub fn note(&self, status: u16, now_ms: u64) {
        if matches!(status, 401 | 403 | 429) {
            self.0.store(now_ms + HOLD_MS, Ordering::Relaxed);
        }
    }
}

#[derive(Deserialize)]
struct Response {
    #[serde(default, rename = "systemMessages")]
    system_messages: Vec<SystemMessage>,
    #[serde(default)]
    locations: Vec<serde::de::IgnoredAny>,
    #[serde(default, rename = "stopEvents")]
    stop_events: Vec<StopEvent>,
}

#[derive(Deserialize)]
struct SystemMessage {
    #[serde(rename = "type")]
    kind: Option<String>,
    code: Option<i64>,
    text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StopEvent {
    is_cancelled: Option<bool>,
    departure_time_planned: Option<String>,
    departure_time_estimated: Option<String>,
    location: Option<Location>,
    transportation: Option<Transportation>,
    properties: Option<EventProperties>,
}

#[derive(Deserialize)]
struct Location {
    name: Option<String>,
    properties: Option<LocationProperties>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocationProperties {
    platform: Option<String>,
    platform_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Transportation {
    disassembled_name: Option<String>,
    product: Option<Product>,
    destination: Option<Destination>,
}

#[derive(Deserialize)]
struct Product {
    class: Option<u8>,
}

#[derive(Deserialize)]
struct Destination {
    name: Option<String>,
}

#[derive(Deserialize)]
struct EventProperties {
    #[serde(rename = "RealtimeTripId")]
    realtime_trip_id: Option<String>,
    #[serde(rename = "AVMSTripID")]
    avms_trip_id: Option<String>,
}

fn non_empty(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

/// Labels no client mistakes for a Swiss category, so nothing asks for a
/// formation or reads a train class from them.
fn category(class: u8) -> &'static str {
    match class {
        TRAIN => "Train",
        METRO => "Metro",
        LIGHT_RAIL => "Light Rail",
        BUS => "Bus",
        FERRY => "Ferry",
        _ => "",
    }
}

/// Regional trains send their run number as the line, which reads as a bus
/// route, so they show the operator's name.
fn line(class: u8, name: &str) -> String {
    if class == TRAIN && name.bytes().all(|b| b.is_ascii_digit()) {
        "TrainLink".to_string()
    } else {
        name.to_string()
    }
}

/// The destination up to its first comma, which drops the suburb. A loop that
/// leaves the board's own stop and comes back shows its via part instead.
fn destination(class: u8, name: &str, board_stop: &str) -> String {
    let head = name.split(',').next().unwrap_or(name).trim();
    let head = if class == LIGHT_RAIL { head.strip_suffix(" Light Rail").unwrap_or(head) } else { head };
    if let Some((end, via)) = head.split_once(" via ") {
        let own = board_stop.split(',').map(str::trim).any(|part| part == end || part.starts_with(&format!("{end} ")));
        if own {
            return format!("via {via}");
        }
    }
    head.to_string()
}

/// Platform number for rail, stand letter for buses, wharf and side for
/// ferries. Light rail stops have one platform per direction, so none shows.
fn platform(class: u8, props: Option<&LocationProperties>) -> String {
    let Some(props) = props else { return String::new() };
    match class {
        TRAIN | METRO => non_empty(&props.platform_name)
            .and_then(|n| n.strip_prefix("Platform "))
            .map(str::to_string)
            .unwrap_or_default(),
        BUS => non_empty(&props.platform).unwrap_or_default().to_string(),
        FERRY => non_empty(&props.platform_name)
            .and_then(|n| n.strip_prefix("Wharf "))
            .and_then(|n| n.split_once(", Side "))
            .map(|(wharf, side)| format!("{wharf}{side}"))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// The trip a vehicle id names, without its version and replacement marks:
/// `47344-70548:1000` and `47344-70548-R:X` are both `47344-70548`.
fn trip_stem(avms: &str) -> &str {
    let base = avms.split(':').next().unwrap_or(avms);
    base.strip_suffix("-R").unwrap_or(base)
}

struct Row {
    class: u8,
    flat: FlatDeparture,
    realtime_id: Option<String>,
    stem: Option<String>,
    planned: String,
}

/// `iso_to_ms` comes from the caller, as for OJP and PTV, so each build keeps
/// its own timestamp parser.
pub fn parse_departures<F>(json: &str, iso_to_ms: F) -> Result<Vec<FlatDeparture>, UpstreamError>
where
    F: Fn(&str) -> f64,
{
    let body: Response = serde_json::from_str(json).map_err(|e| UpstreamError::Unparseable(e.to_string()))?;
    if body.locations.is_empty() {
        return Err(UpstreamError::Unparseable("no stop matches the id".into()));
    }
    for message in &body.system_messages {
        if message.kind.as_deref() == Some("error") && message.code != Some(NO_SERVING_LINES) {
            let text = message.text.clone().unwrap_or_default();
            return Err(UpstreamError::Unparseable(format!("{:?} {text}", message.code)));
        }
    }

    let rows: Vec<Row> = body
        .stop_events
        .iter()
        .filter_map(|e| {
            let t = e.transportation.as_ref()?;
            let class = t.product.as_ref()?.class?;
            if category(class).is_empty() {
                return None;
            }
            let planned = e.departure_time_planned.as_deref()?;
            let planned_ms = iso_to_ms(planned);
            let delay = e.departure_time_estimated.as_deref().and_then(|est| {
                let minutes = ((iso_to_ms(est) - planned_ms) / 60000.0).round() as i64;
                // Signed: an early run counts down to its real time. Apps
                // released before early running was sent ignore a negative.
                (minutes != 0).then_some(minutes)
            });
            let location = e.location.as_ref();
            let board_stop = location.and_then(|l| non_empty(&l.name)).unwrap_or_default();
            let to = t.destination.as_ref().and_then(|d| non_empty(&d.name)).unwrap_or("?");
            let props = e.properties.as_ref();
            Some(Row {
                class,
                flat: FlatDeparture {
                    to: destination(class, to, board_stop),
                    category: category(class).to_string(),
                    number: line(class, non_empty(&t.disassembled_name).unwrap_or_default()),
                    departure: (planned_ms / 1000.0) as i64,
                    delay,
                    platform: platform(class, location.and_then(|l| l.properties.as_ref())),
                    platform_changed: false,
                    train_number: None,
                    operator_ref: None,
                    cancelled: e.is_cancelled.unwrap_or(false),
                    id: None,
                },
                realtime_id: props.and_then(|p| non_empty(&p.realtime_trip_id)).map(str::to_string),
                stem: props.and_then(|p| non_empty(&p.avms_trip_id)).map(|a| trip_stem(a).to_string()),
                planned: planned.to_string(),
            })
        })
        .collect();

    // A light rail trip run by a replacement vehicle is listed twice: the
    // timetabled trip cancelled, and an extra trip with no realtime id carrying
    // the estimate. The pair is one running tram, under the timetabled trip's id
    // so tracking holds across the switch.
    let twin_of: HashMap<(String, String), String> = rows
        .iter()
        .filter(|r| r.class == LIGHT_RAIL && r.flat.cancelled)
        .filter_map(|r| Some(((r.stem.clone()?, r.planned.clone()), r.realtime_id.clone()?)))
        .collect();
    let replaced: std::collections::HashSet<(String, String)> = rows
        .iter()
        .filter(|r| r.class == LIGHT_RAIL && !r.flat.cancelled && r.realtime_id.is_none())
        .filter_map(|r| r.stem.clone().map(|s| (s, r.planned.clone())))
        .filter(|key| twin_of.contains_key(key))
        .collect();

    let mut out: Vec<FlatDeparture> = rows
        .into_iter()
        .filter_map(|mut r| {
            let key = r.stem.clone().map(|s| (s, r.planned.clone()));
            if r.class == LIGHT_RAIL && r.flat.cancelled && key.as_ref().is_some_and(|k| replaced.contains(k)) {
                return None;
            }
            let trip = match (&r.realtime_id, &key) {
                (Some(rt), _) => Some(rt.clone()),
                (None, Some(k)) if r.class == LIGHT_RAIL => {
                    Some(twin_of.get(k).cloned().unwrap_or_else(|| format!("stem:{}", k.0)))
                }
                _ => None,
            };
            r.flat.id = trip.map(|trip| journey_id(&format!("{}|{trip}|{}", r.class, r.planned)));
            Some(r.flat)
        })
        .collect();

    // Stable, so rows in the same minute keep the monitor's order.
    out.sort_by_key(|r| r.departure);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAIL: &str = include_str!("../fixtures/nsw_rail_departures.json");
    const BUS: &str = include_str!("../fixtures/nsw_bus_departures.json");
    const FERRY: &str = include_str!("../fixtures/nsw_ferry_departures.json");
    const LIGHT_RAIL: &str = include_str!("../fixtures/nsw_light_rail_departures.json");
    const NO_LINES: &str = include_str!("../fixtures/nsw_no_serving_lines.json");
    const UNKNOWN: &str = include_str!("../fixtures/nsw_unknown_stop.json");

    fn iso_to_ms(iso: &str) -> f64 {
        let clock = &iso[11..19];
        let parts: Vec<f64> = clock.split(':').map(|v| v.parse().unwrap()).collect();
        (parts[0] * 3600.0 + parts[1] * 60.0 + parts[2]) * 1000.0
    }

    fn at(h: i64, m: i64) -> i64 {
        h * 3600 + m * 60
    }

    fn parse(json: &str) -> Vec<FlatDeparture> {
        parse_departures(json, iso_to_ms).unwrap()
    }

    #[test]
    fn local_ids_are_a_stop_and_a_known_mode() {
        assert_eq!(parse_local_id("200060-train"), Some(("200060", "train")));
        assert_eq!(parse_local_id("G2150132-tram"), Some(("G2150132", "tram")));
        assert_eq!(parse_local_id("200020-special"), Some(("200020", "special")));
        assert_eq!(parse_local_id("206710-bus"), Some(("206710", "bus")));
        for bad in ["200060", "200060-coach", "-train", "20x060-train", "200060-train-bus", "G-train", "../1-bus"] {
            assert_eq!(parse_local_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn url_asks_one_mode_with_its_limit_and_no_macro() {
        let url = departures_url("http://stub/", "200060", "train").unwrap();
        assert!(url.starts_with("http://stub/v1/tp/departure_mon?outputFormat=rapidJSON"), "{url}");
        assert!(url.contains("&mode=direct&"));
        assert!(url.contains("&name_dm=200060&"));
        assert!(url.contains("&limit=80"));
        assert!(!url.contains("departureMonitorMacro"));
        for excluded in [4, 5, 7, 9, 11] {
            assert!(url.contains(&format!("&exclMOT_{excluded}=1")), "{excluded}");
        }
        for kept in [1, 2] {
            assert!(!url.contains(&format!("&exclMOT_{kept}=1")), "{kept}");
        }
        assert!(departures_url("http://stub", "206710", "bus").unwrap().contains("&limit=150"));
        assert!(departures_url("http://stub", "200020", "tram").unwrap().contains("&limit=40"));
        assert!(departures_url("http://stub", "200020", "special").unwrap().contains("&limit=40"));
        assert_eq!(departures_url("http://stub", "200020", "coach"), None);
    }

    #[test]
    fn rail_shows_line_platform_number_and_delay() {
        let rows = parse(RAIL);
        assert_eq!(rows.len(), 5);

        let t2 = &rows[0];
        assert_eq!((t2.number.as_str(), t2.category.as_str()), ("T2", "Train"));
        assert_eq!(t2.to, "City Circle via Town Hall");
        assert_eq!(t2.platform, "17");
        assert_eq!(t2.departure, at(9, 7));
        assert_eq!(t2.delay, None);
        assert!(!t2.cancelled);

        let m1 = &rows[1];
        assert_eq!((m1.number.as_str(), m1.category.as_str()), ("M1", "Metro"));
        assert_eq!(m1.platform, "27");

        // A regional train sends its run number as the line.
        let regional = rows.iter().find(|r| r.to == "Southern Cross (Melbourne)").unwrap();
        assert_eq!(regional.number, "TrainLink");
        assert_eq!(regional.platform, "1");
    }

    #[test]
    fn ids_come_from_the_realtime_trip_and_stay_when_the_vehicle_id_appears() {
        let rows = parse(RAIL);
        // The T3 row has a realtime trip id and no vehicle trip id yet.
        let t3 = rows.iter().find(|r| r.number == "T3").unwrap();
        assert!(t3.id.is_some());
        let with_vehicle = RAIL.replacen(
            r#""RealtimeTripId": "702X.1247.157.2.A.8.93750826""#,
            r#""RealtimeTripId": "702X.1247.157.2.A.8.93750826", "AVMSTripID": "702X.1247.157.2.A.8.93750826""#,
            1,
        );
        assert_ne!(with_vehicle, RAIL);
        let again = parse(&with_vehicle);
        assert_eq!(again.iter().find(|r| r.number == "T3").unwrap().id, t3.id);

        let ids: std::collections::HashSet<_> = rows.iter().map(|r| r.id).collect();
        assert_eq!(ids.len(), rows.len());
    }

    #[test]
    fn buses_show_the_stand_and_a_loop_shows_its_via() {
        let rows = parse(BUS);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].number, "120");
        assert_eq!(rows[0].category, "Bus");
        assert_eq!(rows[0].platform, "B");
        // Leaves the board's own stop and comes back to it.
        assert_eq!(rows[0].to, "via City QVB");
        // 2 min 12 s late rounds to 2.
        assert_eq!(rows[0].delay, Some(2));
        let dee_why = rows.iter().find(|r| r.number == "160X").unwrap();
        assert_eq!(dee_why.to, "Dee Why");
        assert_eq!(dee_why.platform, "A");
        assert_eq!(dee_why.delay, Some(9));
        assert_eq!(rows.iter().find(|r| r.number == "533").unwrap().platform, "E");
    }

    #[test]
    fn an_early_bus_has_a_negative_delay_and_on_time_has_none() {
        let early = BUS.replacen("2026-12-20T09:19:24Z", "2026-12-20T09:06:48Z", 1);
        assert_ne!(early, BUS);
        let rows = parse(&early);
        // Planned 09:10, estimated 09:06:48: 3 min 12 s early rounds to 3.
        assert_eq!(rows.iter().find(|r| r.number == "160X").unwrap().delay, Some(-3));
        assert_eq!(rows.iter().find(|r| r.number == "533").unwrap().delay, None);
    }

    #[test]
    fn ferries_show_wharf_and_side() {
        let rows = parse(FERRY);
        assert_eq!(rows.len(), 3);
        assert_eq!((rows[0].number.as_str(), rows[0].category.as_str()), ("F4", "Ferry"));
        assert_eq!(rows[0].platform, "5A");
        assert_eq!(rows.iter().find(|r| r.number == "MFF").unwrap().platform, "2A");
        assert_eq!(rows.iter().find(|r| r.number == "F1").unwrap().to, "Manly");
    }

    #[test]
    fn a_replaced_light_rail_trip_is_one_running_row() {
        let rows = parse(LIGHT_RAIL);
        // Two replaced pairs, one ordinary row, one extra whose cancelled twin is past the limit.
        assert_eq!(rows.len(), 4, "{rows:?}");
        assert!(rows.iter().all(|r| !r.cancelled));
        assert!(rows.iter().all(|r| r.platform.is_empty()));
        assert!(rows.iter().all(|r| r.category == "Light Rail"));

        let kingsford = &rows[0];
        assert_eq!((kingsford.number.as_str(), kingsford.to.as_str()), ("L3", "Juniors Kingsford"));
        assert_eq!(kingsford.departure, at(10, 47));
        assert_eq!(kingsford.delay, Some(2));
        let randwick = &rows[1];
        assert_eq!((randwick.number.as_str(), randwick.to.as_str()), ("L2", "Randwick"));
        assert_eq!(randwick.delay, Some(5));

        // A replaced trip keeps the id it had before it was replaced.
        let plain = LIGHT_RAIL.replace(r#""isCancelled": true,"#, "");
        let before = parse_departures(&plain, iso_to_ms).unwrap();
        let original = before.iter().find(|r| r.number == "L3" && r.departure == at(10, 47) && r.id.is_some() && r.delay.is_none()).unwrap();
        assert_eq!(kingsford.id, original.id);

        let unpaired = rows.iter().find(|r| r.departure == at(11, 2)).unwrap();
        assert_eq!(unpaired.to, "Juniors Kingsford");
        assert!(unpaired.id.is_some());
        assert_eq!(rows.iter().find(|r| r.number == "L1").unwrap().to, "Dulwich Hill");
    }

    #[test]
    fn a_stop_with_no_serving_lines_is_an_empty_board() {
        assert!(parse(NO_LINES).is_empty());
    }

    #[test]
    fn an_unknown_stop_is_an_upstream_error() {
        assert!(parse_departures(UNKNOWN, iso_to_ms).is_err());
    }

    #[test]
    fn any_other_system_error_is_an_upstream_error() {
        let failed = NO_LINES.replace("-4050", "-8011");
        assert_ne!(failed, NO_LINES);
        assert!(parse_departures(&failed, iso_to_ms).is_err());
        assert!(parse_departures("not json", iso_to_ms).is_err());
    }

    #[test]
    fn school_coach_and_unknown_classes_are_dropped() {
        for class in [7, 11, 10] {
            let other = BUS.replacen(r#""class": 5"#, &format!(r#""class": {class}"#), 1);
            assert_eq!(parse(&other).len(), 3, "class {class}");
        }
    }

    #[test]
    fn a_refused_key_or_rate_limit_holds_every_call_for_a_minute() {
        for status in [401, 403, 429] {
            let hold = Hold::default();
            assert!(hold.check(1_000).is_ok());
            hold.note(status, 1_000);
            assert!(hold.check(1_000).is_err(), "{status}");
            assert!(hold.check(60_999).is_err(), "{status}");
            assert!(hold.check(61_000).is_ok(), "{status}");
        }
    }

    #[test]
    fn other_answers_do_not_hold() {
        let hold = Hold::default();
        for status in [200, 404, 500, 502, 503] {
            hold.note(status, 1_000);
            assert!(hold.check(1_001).is_ok(), "{status}");
        }
    }

    #[test]
    fn request_refuses_an_id_that_is_not_a_stop_and_mode() {
        assert!(request("http://stub", "200060-train").unwrap().contains("&name_dm=200060&"));
        assert!(request("http://stub", "200060").is_err());
        assert!(request("http://stub", "200060-coach").is_err());
    }

    #[test]
    fn credentials_need_a_key() {
        assert_eq!(authorization(Some("abc".into())).unwrap(), "apikey abc");
        assert!(authorization(Some(String::new())).is_err());
        assert!(authorization(None).is_err());
    }
}
