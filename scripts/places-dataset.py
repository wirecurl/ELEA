#!/usr/bin/env python3
"""Builds crates/server/data/places.bin, the server's offline geocoding dataset, from GeoNames.

Downloads cities500.zip, admin1CodesASCII.txt and alternateNamesV2.zip from https://download.geonames.org/export/dump/
(CC BY 4.0) into a temporary directory and writes every populated place except sections of other places and abandoned,
destroyed or historical ones, with the names it also has in the languages of the interface. The file is read by crates/server/src/geocoding.rs, which documents the format; the same
downloads give the same file.

Usage: scripts/places-dataset.py
"""

import datetime
import io
import math
import struct
import sys
import tempfile
import unicodedata
import urllib.request
import zipfile
from pathlib import Path

SOURCE = "https://download.geonames.org/export/dump/"
OUTPUT = Path(__file__).resolve().parent.parent / "crates" / "server" / "data" / "places.bin"
MAGIC = b"ELEAPLC2"
# Sections of a city (PPLX) would split one city into its neighbourhoods; the others no longer exist.
LEFT_OUT = {"PPLX", "PPLH", "PPLQ", "PPLW", "PPLCH"}
LANGUAGES = {"de", "en"}


def download(name, directory):
    path = directory / name
    with urllib.request.urlopen(SOURCE + name, timeout=120) as response, open(path, "wb") as file:
        while chunk := response.read(1 << 20):
            file.write(chunk)
    return path


def short(text, limit, what):
    data = text.encode("utf-8")
    if len(data) > limit:
        sys.exit(f"{what} is longer than {limit} bytes: {text!r}")
    return data


def folded(name):
    decomposed = unicodedata.normalize("NFKD", name)
    return "".join(char for char in decomposed if not unicodedata.combining(char)).casefold()


def other_names(path, names):
    """The current names in LANGUAGES of the places in `names` that differ from the one there, by place."""
    found = {}
    with zipfile.ZipFile(path) as archive, archive.open("alternateNamesV2.txt") as raw:
        for line in io.TextIOWrapper(raw, encoding="utf-8"):
            _, geonameid, language, name, _, _, colloquial, historic, *_ = line.rstrip("\n").split("\t")
            place = int(geonameid)
            if language not in LANGUAGES or place not in names or colloquial == "1" or historic == "1":
                continue
            others = found.setdefault(place, {})
            if folded(name) != folded(names[place]):
                others.setdefault(folded(name), name)
    return {place: sorted(others.values()) for place, others in found.items()}


def cell_of(latitude, longitude):
    row = min(max(math.floor(latitude) + 90, 0), 179)
    column = min(max(math.floor(longitude) + 180, 0), 359)
    return row, column


def fraction(value, base):
    return round((value - base) * 65535)


def main():
    with tempfile.TemporaryDirectory() as scratch:
        directory = Path(scratch)
        admin1_path = download("admin1CodesASCII.txt", directory)
        cities_path = download("cities500.zip", directory)
        names_path = download("alternateNamesV2.zip", directory)
        retrieved = datetime.datetime.now(datetime.UTC).date().isoformat()

        admin1 = {}
        with open(admin1_path, encoding="utf-8") as file:
            for line in file:
                code, name, *_ = line.rstrip("\n").split("\t")
                admin1[code] = name

        places = []
        with zipfile.ZipFile(cities_path) as archive, archive.open("cities500.txt") as raw:
            for line in io.TextIOWrapper(raw, encoding="utf-8"):
                fields = line.rstrip("\n").split("\t")
                geonameid, name, latitude, longitude = fields[0], fields[1], fields[4], fields[5]
                feature_class, feature_code, country, admin1_code = fields[6], fields[7], fields[8], fields[10]
                population = int(fields[14] or 0)
                if feature_class != "P" or feature_code in LEFT_OUT:
                    continue
                if len(country) != 2 or not country.isascii() or not country.isupper():
                    sys.exit(f"place {geonameid} has no country code: {country!r}")
                region = admin1.get(f"{country}.{admin1_code}", "")
                places.append((int(geonameid), name, float(latitude), float(longitude), country, region, population))
        others = other_names(names_path, {place[0]: place[1] for place in places})

    regions = sorted({(country, region) for *_, country, region, _ in places})
    if len(regions) > 0xFFFF:
        sys.exit("too many regions")
    region_index = {region: index for index, region in enumerate(regions)}

    def ordered(place):
        geonameid, _, latitude, longitude, *_ = place
        row, column = cell_of(latitude, longitude)
        return row * 360 + column, geonameid

    places.sort(key=ordered)
    cells = {}
    for place in places:
        cell, _ = ordered(place)
        cells[cell] = cells.get(cell, 0) + 1
    if max(cells.values()) > 0xFFFF:
        sys.exit("too many places in one cell")

    out = bytearray(MAGIC)
    version = short(f"GeoNames {retrieved}", 255, "version")
    out += struct.pack("<B", len(version)) + version
    out += struct.pack("<H", len(regions))
    for country, region in regions:
        name = short(region, 255, "region")
        out += country.encode("ascii") + struct.pack("<B", len(name)) + name
    out += struct.pack("<I", len(cells))
    for cell, count in sorted(cells.items()):
        out += struct.pack("<HH", cell, count)
    out += struct.pack("<I", len(places))
    for geonameid, name, latitude, longitude, country, region, population in places:
        row, column = cell_of(latitude, longitude)
        encoded = short(name, 255, "name")
        out += struct.pack(
            "<IHHHBB",
            geonameid,
            fraction(latitude, row - 90),
            fraction(longitude, column - 180),
            region_index[(country, region)],
            round(10 * math.log2(population + 1)),
            len(encoded),
        )
        out += encoded
        alternatives = [short(other, 255, "name") for other in others.get(geonameid, [])]
        out += struct.pack("<B", len(alternatives))
        for other in alternatives:
            out += struct.pack("<B", len(other)) + other

    temporary = OUTPUT.with_suffix(".tmp")
    temporary.write_bytes(out)
    temporary.replace(OUTPUT)
    print(f"{OUTPUT}: {len(places)} places, {len(regions)} regions, {len(out)} bytes, GeoNames of {retrieved}")


if __name__ == "__main__":
    main()
