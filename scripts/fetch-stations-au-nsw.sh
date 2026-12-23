#!/bin/bash
# Writes data/stations-au-nsw.json from the Greater Sydney GTFS schedule. Kept
# apart from stations.json so the Didok update never touches these rows. Pass
# --buses to include bus stops.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
OUTPUT="$SCRIPT_DIR/../data/stations-au-nsw.json"

URL="https://opendata.transport.nsw.gov.au/data/dataset/d1f68d4f-b778-44df-9823-cf2fa922e47f/resource/67974f14-01bf-47b7-bfa5-c7f2f8a950ca/download/full_greater_sydney_gtfs_static_0.zip"

ZIP=$(mktemp)
trap 'rm -f "$ZIP"' EXIT

echo "Downloading Greater Sydney GTFS schedule..."
curl -sfL -o "$ZIP" "$URL"
echo "  Got $(du -h "$ZIP" | cut -f1)"

python3 "$SCRIPT_DIR/stations_au_nsw.py" "$ZIP" "$OUTPUT" "$@"
