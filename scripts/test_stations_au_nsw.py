import os
import re
import unittest

from stations_au_nsw import BOX, check_counts, stations_from_feed


def stop(stop_id, name, lat, lon, parent="", location_type=""):
    return {
        "stop_id": stop_id,
        "stop_name": name,
        "stop_lat": str(lat),
        "stop_lon": str(lon),
        "parent_station": parent,
        "location_type": location_type,
    }


STOPS = [
    # One parent served by train, metro, light rail, ferry and bus.
    stop("200100", "Harbour Station", -33.86000, 151.21000, location_type="1"),
    stop("2001001", "Harbour Station Platform 1", -33.86010, 151.21000, "200100"),
    stop("2001002", "Harbour Station Platform 2", -33.86020, 151.21000, "200100"),
    stop("2001003", "Harbour Metro Platform", -33.86030, 151.21010, "200100"),
    stop("2001004", "Harbour Light Rail", -33.86100, 151.21100, "200100"),
    stop("2001005", "Harbour Wharf 1", -33.85900, 151.21200, "200100"),
    stop("2001006", "Harbour Stand A", -33.86200, 151.21300, "200100"),
    # A kerbside bus stop grouped under a G parent, with a replacement bus stop.
    stop("G2002001", "Elm St", -33.87000, 151.20000, location_type="1"),
    stop("2002001", "Elm St", -33.87000, 151.20000, "G2002001"),
    stop("2002002", "Elm St, Replacement", -33.87010, 151.20010, "G2002001"),
    # Served only by school buses and coaches.
    stop("G2003001", "School Rd", -33.88000, 151.19000, location_type="1"),
    stop("2003001", "School Rd", -33.88000, 151.19000, "G2003001"),
    # Outside the box.
    stop("400100", "Far Station", -36.50000, 148.00000, location_type="1"),
    stop("4001001", "Far Station Platform 1", -36.50000, 148.00000, "400100"),
]

# route_type by stop, as read from routes, trips and stop_times.
SERVED = {
    "2001001": {2},
    "2001002": {106},
    "2001003": {401},
    "2001004": {900},
    "2001005": {4},
    "2001006": {700, 712},
    "2002001": {700},
    "2002002": {714},
    "2003001": {712, 204},
    "4001001": {2},
}


class StationsFromFeedTest(unittest.TestCase):
    def rows(self, buses):
        return {r["id"]: r for r in stations_from_feed(STOPS, SERVED, buses=buses)}

    def test_a_parent_gives_one_row_per_mode(self):
        rows = self.rows(buses=True)
        self.assertEqual(
            sorted(i for i in rows if i.startswith("au-nsw-200100-")),
            ["au-nsw-200100-bus", "au-nsw-200100-special", "au-nsw-200100-train", "au-nsw-200100-tram"],
        )
        train = rows["au-nsw-200100-train"]
        self.assertEqual(train["name"], "Harbour Station")
        self.assertEqual(train["mode"], "train")
        # Metro sits under train, at the centre of the train and metro platforms.
        self.assertEqual((train["lat"], train["lon"]), (-33.8602, 151.21003))
        self.assertNotIn("stop_ids", train)

    def test_buses_are_left_out_unless_asked(self):
        rows = self.rows(buses=False)
        self.assertNotIn("au-nsw-200100-bus", rows)
        self.assertFalse(any(r["mode"] == "bus" for r in rows.values()))

    def test_a_grouped_bus_stop_names_its_stops_including_replacement_buses(self):
        elm = self.rows(buses=True)["au-nsw-G2002001-bus"]
        self.assertEqual(elm["stop_ids"], "2002001,2002002")

    def test_a_stop_served_only_by_school_buses_and_coaches_gives_no_row(self):
        self.assertFalse(any("2003001" in i for i in self.rows(buses=True)))

    def test_a_stop_outside_the_box_gives_no_row(self):
        self.assertFalse(any("400100" in i for i in self.rows(buses=True)))

    def test_rows_are_sorted_by_id(self):
        ids = [r["id"] for r in stations_from_feed(STOPS, SERVED, buses=True)]
        self.assertEqual(ids, sorted(ids))


class CheckCountsTest(unittest.TestCase):
    def rows(self, **modes):
        return [{"id": f"{m}{i}", "mode": m} for m, n in modes.items() for i in range(n)]

    def test_a_mode_losing_more_than_a_tenth_fails(self):
        with self.assertRaises(SystemExit):
            check_counts(self.rows(train=100, tram=50), self.rows(train=89, tram=50))

    def test_small_changes_and_new_modes_pass(self):
        check_counts(self.rows(train=100), self.rows(train=91, bus=5000))
        check_counts([], self.rows(train=10))


class BoxTest(unittest.TestCase):
    def test_box_equals_the_registry_entry(self):
        here = os.path.dirname(os.path.abspath(__file__))
        with open(os.path.join(here, "..", "core", "src", "region.rs"), encoding="utf-8") as f:
            source = f.read()
        entry = source[source.index("pub const NEW_SOUTH_WALES"):]
        bounds = re.search(r"Bounds \{([^}]*)\}", entry).group(1)
        registry = {k: float(v) for k, v in re.findall(r"(\w+): (-?[\d.]+)", bounds)}
        self.assertEqual(registry, BOX)


if __name__ == "__main__":
    unittest.main()
