//! The regions the API serves. Adding a region is adding one entry to
//! `REGIONS` plus its station data: no route names a country.

/// Where a region's departures come from. Each build dispatches on this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Ojp,
    Ptv,
    Nsw,
}

/// Coverage box in degrees, inclusive on every edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub lat_min: f64,
    pub lat_max: f64,
    pub lon_min: f64,
    pub lon_max: f64,
}

impl Bounds {
    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        lat >= self.lat_min && lat <= self.lat_max && lon >= self.lon_min && lon <= self.lon_max
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Region {
    pub id: &'static str,
    pub bounds: Bounds,
    /// IANA zone the region's departure times are shown in.
    pub timezone: &'static str,
    /// Station id prefix. Swiss ids stay bare so saved favourites and caches
    /// keep working, every other region's ids carry a prefix with no `:` or `,`.
    pub id_prefix: &'static str,
    pub source: Source,
    /// Whether `/v1/formation` has data for this region's trains.
    pub formation: bool,
    /// Whether `/v1/nearby` lists the region's stations only to a client that
    /// names it in `regions`. An app released before the region existed would
    /// read its stations as Swiss and show their times in the wrong zone.
    pub opt_in: bool,
}

impl Region {
    /// The id the region's source knows the station by.
    pub fn local_id<'a>(&self, station_id: &'a str) -> &'a str {
        station_id.strip_prefix(self.id_prefix).unwrap_or(station_id)
    }
}

pub const SWITZERLAND: Region = Region {
    id: "ch",
    bounds: Bounds { lat_min: 45.8, lat_max: 47.8, lon_min: 5.9, lon_max: 10.5 },
    timezone: "Europe/Zurich",
    id_prefix: "",
    source: Source::Ojp,
    formation: true,
    opt_in: false,
};

/// Melbourne's trains and trams. Geelong and Ballarat fall outside the box.
pub const VICTORIA: Region = Region {
    id: "au-vic",
    bounds: Bounds { lat_min: -38.50, lat_max: -37.40, lon_min: 144.40, lon_max: 145.70 },
    timezone: "Australia/Melbourne",
    id_prefix: "au-vic-",
    source: Source::Ptv,
    formation: false,
    opt_in: false,
};

/// Sydney with the Blue Mountains, the Central Coast, Newcastle and Wollongong.
/// Canberra falls outside the box.
pub const NEW_SOUTH_WALES: Region = Region {
    id: "au-nsw",
    bounds: Bounds { lat_min: -35.00, lat_max: -32.00, lon_min: 149.50, lon_max: 152.25 },
    timezone: "Australia/Sydney",
    id_prefix: "au-nsw-",
    source: Source::Nsw,
    formation: false,
    opt_in: true,
};

/// Switzerland stays first: it is the fallback for any id no prefix claims.
pub static REGIONS: &[Region] = &[SWITZERLAND, VICTORIA, NEW_SOUTH_WALES];

pub fn region_for_station_id(id: &str) -> &'static Region {
    region_for_station_id_in(REGIONS, id)
}

pub fn region_for_point(lat: f64, lon: f64) -> Option<&'static Region> {
    region_for_point_in(REGIONS, lat, lon)
}

/// Longest matching prefix wins, so a bare id falls to the empty prefix.
/// `regions` must be non-empty with the fallback first.
pub fn region_for_station_id_in<'a>(regions: &'a [Region], id: &str) -> &'a Region {
    regions
        .iter()
        .filter(|r| id.starts_with(r.id_prefix))
        .max_by_key(|r| r.id_prefix.len())
        .unwrap_or(&regions[0])
}

/// Whether `/v1/nearby` lists a station to a client whose `regions` parameter
/// is `asked`, a comma-separated list of region ids. Unknown ids are ignored.
pub fn visible_in_nearby(station_id: &str, asked: Option<&str>) -> bool {
    let region = region_for_station_id(station_id);
    !region.opt_in || asked.unwrap_or_default().split(',').any(|id| id.trim() == region.id)
}

pub fn region_for_point_in(regions: &[Region], lat: f64, lon: f64) -> Option<&Region> {
    regions.iter().find(|r| r.bounds.contains(lat, lon))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ELSEWHERE: Region = Region {
        id: "xx",
        bounds: Bounds { lat_min: -10.0, lat_max: -9.0, lon_min: 20.0, lon_max: 21.0 },
        timezone: "Etc/UTC",
        id_prefix: "xx-north-",
        source: Source::Ojp,
        formation: false,
        opt_in: false,
    };
    const TEST_REGIONS: &[Region] = &[SWITZERLAND, ELSEWHERE];

    #[test]
    fn bare_id_is_switzerland() {
        assert_eq!(region_for_station_id("8503000").id, "ch");
    }

    #[test]
    fn prefixed_id_is_its_region() {
        assert_eq!(region_for_station_id_in(TEST_REGIONS, "xx-north-1071").id, "xx");
    }

    #[test]
    fn unknown_prefix_falls_back_to_switzerland() {
        assert_eq!(region_for_station_id_in(TEST_REGIONS, "yy-south-1071").id, "ch");
        assert_eq!(region_for_station_id("yy-south-1071").id, "ch");
    }

    #[test]
    fn switzerland_is_the_fallback_and_has_formation() {
        assert_eq!(REGIONS[0], SWITZERLAND);
        assert_eq!(SWITZERLAND.source, Source::Ojp);
        assert!(SWITZERLAND.formation);
    }

    #[test]
    fn bern_is_switzerland_and_canberra_is_nowhere() {
        assert_eq!(region_for_point(46.9480, 7.4474).map(|r| r.id), Some("ch"));
        assert_eq!(region_for_point(-35.2809, 149.1300), None);
    }

    #[test]
    fn central_and_newcastle_are_new_south_wales() {
        assert_eq!(region_for_point(-33.8832, 151.2070).map(|r| r.id), Some("au-nsw"));
        assert_eq!(region_for_point(-32.9249, 151.7562).map(|r| r.id), Some("au-nsw"));
        assert_eq!(region_for_point(-37.8213, 145.0364).map(|r| r.id), Some("au-vic"));
    }

    #[test]
    fn nsw_ids_go_to_the_nsw_source_without_formation() {
        let r = region_for_station_id("au-nsw-200060-train");
        assert_eq!(r.id, "au-nsw");
        assert_eq!(r.source, Source::Nsw);
        assert_eq!(r.timezone, "Australia/Sydney");
        assert!(!r.formation);
        assert_eq!(r.local_id("au-nsw-200060-train"), "200060-train");
    }

    #[test]
    fn point_inside_another_box_is_that_region() {
        assert_eq!(region_for_point_in(TEST_REGIONS, -9.5, 20.5).map(|r| r.id), Some("xx"));
    }

    #[test]
    fn glenferrie_is_victoria_and_geelong_is_nowhere() {
        assert_eq!(region_for_point(-37.8213, 145.0364).map(|r| r.id), Some("au-vic"));
        assert_eq!(region_for_point(-38.1499, 144.3617), None);
    }

    #[test]
    fn victorian_ids_go_to_ptv_without_formation() {
        let r = region_for_station_id("au-vic-1105");
        assert_eq!(r.id, "au-vic");
        assert_eq!(r.source, Source::Ptv);
        assert_eq!(r.timezone, "Australia/Melbourne");
        assert!(!r.formation);
        assert_eq!(r.local_id("au-vic-1105"), "1105");
        assert_eq!(SWITZERLAND.local_id("8503000"), "8503000");
    }

    #[test]
    fn a_sydney_row_is_shown_only_to_a_client_that_names_its_region() {
        let sydney = "au-nsw-200060-train";
        assert!(!visible_in_nearby(sydney, None));
        assert!(!visible_in_nearby(sydney, Some("")));
        assert!(!visible_in_nearby(sydney, Some("ch,au-vic")));
        assert!(visible_in_nearby(sydney, Some("au-nsw")));
        assert!(visible_in_nearby(sydney, Some("ch, au-vic ,au-nsw")));
        assert!(!visible_in_nearby(sydney, Some("au-nswx,xx")));
    }

    #[test]
    fn swiss_and_melbourne_rows_are_always_shown() {
        for id in ["8507000", "au-vic-1105"] {
            for asked in [None, Some(""), Some("au-nsw"), Some("junk,,")] {
                assert!(visible_in_nearby(id, asked), "{id} {asked:?}");
            }
        }
    }

    #[test]
    fn every_prefix_is_free_of_separators() {
        for r in REGIONS {
            assert!(!r.id_prefix.contains(':') && !r.id_prefix.contains(','), "{}", r.id);
        }
    }
}
