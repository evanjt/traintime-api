"""Build data/stations-au-nsw.json from the Greater Sydney GTFS schedule zip.

One row per parent stop and app mode, at the centre of that mode's stops, so a
station served by trains, light rail and ferries gives three rows that boards
attach to by id. Which modes serve a stop is read from the trips that call
there, since stops.txt does not say.

Usage: stations_au_nsw.py GTFS_ZIP OUTPUT [--buses]
"""

import csv
import io
import json
import os
import sys
import zipfile

# GTFS route types and the app mode each is shown under. Metro sits under
# train, as Central and Chatswood share one parent for both. School buses
# (712) and coaches (204, 205) are left out, and replacement buses (714) are
# buses, so a stop they use during trackwork can be found.
MODES = {2: "train", 106: "train", 401: "train", 900: "tram", 4: "special", 700: "bus", 714: "bus", 3: "bus"}

ID_PREFIX = "au-nsw-"

# Must match the New South Wales region's coverage box in core/src/region.rs.
BOX = {"lat_min": -35.00, "lat_max": -32.00, "lon_min": 149.50, "lon_max": 152.25}

# A refresh that loses more than this share of a mode's rows stops, since a
# truncated or half-published feed looks the same.
MAX_LOSS = 0.10


def in_box(lat, lon):
    return BOX["lat_min"] <= lat <= BOX["lat_max"] and BOX["lon_min"] <= lon <= BOX["lon_max"]


def coord(stop):
    return float(stop["stop_lat"]), float(stop["stop_lon"])


def stations_from_feed(stops, served, buses):
    """Rows from stops.txt rows and {stop_id: route types calling there}."""
    by_id = {s["stop_id"]: s for s in stops}
    groups = {}
    for s in stops:
        modes = {MODES[t] for t in served.get(s["stop_id"], ()) if t in MODES}
        if not buses:
            modes.discard("bus")
        parent = s.get("parent_station") or s["stop_id"]
        for mode in modes:
            groups.setdefault((parent, mode), []).append(s)

    rows = []
    for (parent, mode), members in groups.items():
        points = [coord(m) for m in members]
        lat = sum(p[0] for p in points) / len(points)
        lon = sum(p[1] for p in points) / len(points)
        if not in_box(lat, lon):
            continue
        row = {
            "id": f"{ID_PREFIX}{parent}-{mode}",
            "name": by_id.get(parent, members[0])["stop_name"],
            "lat": round(lat, 5),
            "lon": round(lon, 5),
            "mode": mode,
        }
        # A G parent groups kerbside stops and is no stop the departure
        # monitor answers for, so the stops themselves are listed.
        if parent.startswith("G"):
            row["stop_ids"] = ",".join(sorted(m["stop_id"] for m in members))
        rows.append(row)
    rows.sort(key=lambda r: r["id"])
    return rows


def check_counts(old_rows, new_rows):
    def count(rows):
        out = {}
        for r in rows:
            out[r["mode"]] = out.get(r["mode"], 0) + 1
        return out

    old, new = count(old_rows), count(new_rows)
    for mode, before in old.items():
        after = new.get(mode, 0)
        if after < before * (1 - MAX_LOSS):
            raise SystemExit(f"{mode} would drop from {before} to {after} rows, so the feed is likely incomplete")


def read_csv(feed, name):
    with feed.open(name) as f:
        yield from csv.DictReader(io.TextIOWrapper(f, encoding="utf-8-sig"))


def read_feed(zip_path):
    """stops.txt rows and the route types that call at each stop."""
    with zipfile.ZipFile(zip_path) as feed:
        route_type = {r["route_id"]: int(r["route_type"]) for r in read_csv(feed, "routes.txt")}
        trip_type = {t["trip_id"]: route_type.get(t["route_id"]) for t in read_csv(feed, "trips.txt")}
        served = {}
        with feed.open("stop_times.txt") as f:
            reader = csv.reader(io.TextIOWrapper(f, encoding="utf-8-sig"))
            header = next(reader)
            trip_col, stop_col = header.index("trip_id"), header.index("stop_id")
            for line in reader:
                kind = trip_type.get(line[trip_col])
                if kind is not None:
                    served.setdefault(line[stop_col], set()).add(kind)
        stops = list(read_csv(feed, "stops.txt"))
    return stops, served


def main(zip_path, output, buses):
    stops, served = read_feed(zip_path)
    rows = stations_from_feed(stops, served, buses)
    if os.path.exists(output):
        with open(output, encoding="utf-8") as f:
            check_counts(json.load(f), rows)
    with open(output, "w", encoding="utf-8") as f:
        f.write("[\n")
        f.write(",\n".join(json.dumps(r, ensure_ascii=False, separators=(",", ":")) for r in rows))
        f.write("\n]\n")
    modes = {}
    for r in rows:
        modes[r["mode"]] = modes.get(r["mode"], 0) + 1
    print(f"Wrote {output}: " + ", ".join(f"{n} {m}" for m, n in sorted(modes.items())))


if __name__ == "__main__":
    args = [a for a in sys.argv[1:] if a != "--buses"]
    main(args[0], args[1], "--buses" in sys.argv[1:])
