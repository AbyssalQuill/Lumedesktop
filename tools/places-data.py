#!/usr/bin/env python3
"""Packs the original's place lists into lume-weather's data file.

    python3 tools/places-data.py native-rebuild/core/weather/china_locations.inc \
        native-rebuild/ui/assets/weather/locations.json \
        crates/features/lume-weather/data/places.txt

The places (GeoNames, CC BY 4.0) are the original's, id for id and name for
name; the coordinates keep three decimals (about 100 m). The file is the
手动定位 menu's tree, already in its order (the original sorted by zh-CN
collation, which is pinyin; this sorts by pypinyin):

    P name id lat lon     a province (id empty when it has no own place)
    C name id lat lon     a city of it (id empty likewise)
    D name id lat lon     a district of that city

one line each, tab-separated.
"""
import json
import re
import sys

from pypinyin import lazy_pinyin


def key(name):
    return (lazy_pinyin(name), name)


def main(inc, locations, out):
    coords = {}
    for line in open(inc, encoding="utf8"):
        m = re.match(r'\s*\{(\d+), ([-\d.]+), ([-\d.]+), u8"(.*)"\},', line)
        if m:
            coords[int(m[1])] = (float(m[2]), float(m[3]))
    provinces = {}
    for gid, name, _, _, province, city, level in json.load(open(locations, encoding="utf8")):
        number = int(gid[4:])
        p = provinces.setdefault(province, {"id": None, "cities": {}})
        if level == "province":
            p["id"] = number
            continue
        if not city:
            continue
        c = p["cities"].setdefault(city, {"id": None, "districts": []})
        if level == "city":
            c["id"] = number
        else:
            c["districts"].append((name, number))

    def row(kind, name, number):
        if number is None:
            return f"{kind}\t{name}\t\t\t\n"
        lat, lon = coords[number]
        return f"{kind}\t{name}\t{number}\t{lat:.3f}\t{lon:.3f}\n"

    with open(out, "w", encoding="utf8", newline="\n") as f:
        for pname in sorted(provinces, key=key):
            p = provinces[pname]
            f.write(row("P", pname, p["id"]))
            for cname in sorted(p["cities"], key=key):
                c = p["cities"][cname]
                f.write(row("C", cname, c["id"]))
                for dname, number in sorted(c["districts"], key=lambda d: key(d[0])):
                    f.write(row("D", dname, number))


if __name__ == "__main__":
    main(*sys.argv[1:4])
