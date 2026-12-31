"""Writes the coastlines of a Natural Earth GeoJSON file as the text file that the app holds.

Each line of the output is one piece of coast: longitude and latitude in degrees, in turn.
The data is in the public domain. Version 5.1.2 of this file is in use:
https://raw.githubusercontent.com/nvkelso/natural-earth-vector/v5.1.2/geojson/ne_110m_coastline.geojson

    python3 -I tools/coastlines.py ne_110m_coastline.geojson crates/tracker-app/assets/coastlines.txt
"""

import json
import sys


def line(feature):
    geometry = feature["geometry"]
    if geometry["type"] != "LineString":
        raise SystemExit(f"not a line: {geometry['type']}")
    return " ".join(f"{longitude:.2f} {latitude:.2f}" for longitude, latitude in geometry["coordinates"])


def main():
    source, target = sys.argv[1:]
    with open(source, encoding="utf-8") as file:
        features = json.load(file)["features"]
    with open(target, "w", encoding="utf-8") as file:
        file.writelines(f"{line(feature)}\n" for feature in features)


if __name__ == "__main__":
    main()
