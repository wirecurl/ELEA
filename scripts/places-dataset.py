#!/usr/bin/env python3
"""Builds crates/server/data/places.bin, the server's offline geocoding dataset, from GeoNames.

Downloads cities500.zip, admin1CodesASCII.txt and alternateNamesV2.zip from https://download.geonames.org/export/dump/
(CC BY 4.0) into a temporary directory and writes every populated place except sections of other places and abandoned,
destroyed or historical ones, with its German name and the others it has or had in the languages of the interface. The
file is read by crates/server/src/geocoding.rs, which documents the format; the same downloads give the same file.

Usage: scripts/places-dataset.py
"""

import datetime
import difflib
import io
import math
import re
import struct
import sys
import tempfile
import unicodedata
import urllib.request
import zipfile
from pathlib import Path

SOURCE = "https://download.geonames.org/export/dump/"
OUTPUT = Path(__file__).resolve().parent.parent / "crates" / "server" / "data" / "places.bin"
MAGIC = b"ELEAPLC3"
# Sections of a city (PPLX) would split one city into its neighbourhoods; the others no longer exist.
LEFT_OUT = {"PPLX", "PPLH", "PPLQ", "PPLW", "PPLCH"}
LANGUAGES = {"de", "en"}
# Letters that no decomposition takes the stroke from, and marks written one way or another.
PLAIN = str.maketrans({"ł": "l", "Ł": "L", "ø": "o", "Ø": "O", "đ": "d", "Đ": "D", "ı": "i"} | dict.fromkeys("'’‘ʼʻ`"))
UMLAUTS = str.maketrans({"ä": "ae", "ö": "oe", "ü": "ue", "ß": "ss"})
# Mistakes of the source by GeoNames id: "Neuguitanien" for the French region.
CORRECTED = {11071620: "Neu-Aquitanien"}
# Where the source often gives a small town a German name of another time as if it were current, by country or, for
# Kaliningrad, the GeoNames id of the region. With fewer inhabitants than WELL_KNOWN they are only found by it there.
FORMER = {"CZ", "EE", "FR", "HR", "HU", "LT", "LV", "PL", "RO", "RS", "SI", "SK", "TR", 554230}
WELL_KNOWN = 80_000
# Where the names are German, so another one that begins alike only says more or less: "Hanau am Main", "Hanau".
GERMAN_SPEAKING = {"AT", "DE"}
# Set in the number of a place's other names when the first of them is its German one.
GERMAN = 0x80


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


def plain(name):
    return folded(name.translate(PLAIN))


def words(name):
    """The words of a name, with "St." and "Sankt" as one."""
    return ["sankt" if word == "st" else word for word in re.findall(r"\w+", plain(name))]


def umlauts(name):
    return sum(char in "äöüß" for char in name.casefold())


def german_name(name, candidates, is_region=False, is_german=False):
    """What a place is called in German, unless that is `name` or `name` with an addition, as in "Kanton Luzern".

    `candidates` are its current German names, each with whether it is the preferred and a short one; `is_german` says
    that the place lies in GERMAN_SPEAKING.
    """
    spelled = [(candidate.casefold().translate(UMLAUTS), umlauts(candidate)) for candidate, _, _ in candidates]
    # "Muenchen" stands beside "München".
    candidates = [
        candidate
        for candidate, own in zip(candidates, spelled)
        if not any(own[0] == other[0] and own[1] < other[1] for other in spelled)
    ]
    if not candidates:
        return None

    def rank(candidate):
        german, preferred, is_short = candidate
        # Of a region, the preferred name often says what it is as well: "Kanton Genf".
        flags = (is_short, preferred) if is_region else (preferred, is_short)
        alike = difflib.SequenceMatcher(None, plain(name), plain(german)).ratio()
        return *flags, german == name, alike, -len(german), german

    german = max(candidates, key=rank)[0]
    own, others = words(name), words(german)
    same = [(at, len(own)) for at in range(len(others) - len(own) + 1) if others[at : at + len(own)] == own]
    if is_german and others[:1] == own[:1]:
        same.append((0, 1))
    if not same:
        return german
    # Beyond the case and accents only umlauts count: "Zurich" is "Zürich", but "Osaka" is not "Ōsaka".
    at, count = same[0]
    written = re.findall(r"\w+", german.translate(PLAIN))[at : at + count]
    return german if umlauts("".join(written)) > umlauts(name) else None


def other_names(path, names):
    """The names in LANGUAGES that differ from the one in `names`, also former ones, and the current German ones, by id."""
    found = {}
    german = {}
    with zipfile.ZipFile(path) as archive, archive.open("alternateNamesV2.txt") as raw:
        for line in io.TextIOWrapper(raw, encoding="utf-8"):
            _, geonameid, language, name, preferred, is_short, colloquial, historic, *_ = line.rstrip("\n").split("\t")
            place = int(geonameid)
            if language not in LANGUAGES or place not in names or colloquial == "1":
                continue
            others = found.setdefault(place, {})
            if folded(name) != folded(names[place]):
                others.setdefault(folded(name), name)
            if language == "de" and historic != "1":
                german.setdefault(place, []).append((name, preferred == "1", is_short == "1"))
    return {place: sorted(others.values()) for place, others in found.items()}, german


def called_in_german(regions, places, candidates):
    """The German names of the regions and places that have one of their own, by id."""
    german = {place: german_name(name, candidates.get(place, []), is_region=True) for place, name in regions.items()}
    for geonameid, name, _, _, country, (_, region_id), population in places:
        if population < WELL_KNOWN and not FORMER.isdisjoint((country, region_id)):
            continue
        german[geonameid] = german_name(name, candidates.get(geonameid, []), is_german=country in GERMAN_SPEAKING)
    return {geonameid: name for geonameid, name in (german | CORRECTED).items() if name}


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
                code, name, _, geonameid = line.rstrip("\n").split("\t")
                admin1[code] = name, int(geonameid)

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
                region = admin1.get(f"{country}.{admin1_code}", ("", 0))
                places.append((int(geonameid), name, float(latitude), float(longitude), country, region, population))
        region_names = {geonameid: name for name, geonameid in admin1.values()}
        others, candidates = other_names(names_path, region_names | {place[0]: place[1] for place in places})
        german = called_in_german(region_names, places, candidates)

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
    for country, (region, region_id) in regions:
        out += country.encode("ascii")
        for name in (region, german.get(region_id) or ""):
            encoded = short(name, 255, "region")
            out += struct.pack("<B", len(encoded)) + encoded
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
        own = german.get(geonameid)
        alternatives = [other for other in others.get(geonameid, []) if folded(other) != folded(own or "")]
        if own:
            alternatives.insert(0, own)
        alternatives = [short(other, 255, "name") for other in alternatives]
        if len(alternatives) >= GERMAN:
            sys.exit(f"place {geonameid} has too many names")
        out += struct.pack("<B", len(alternatives) | (GERMAN if own else 0))
        for other in alternatives:
            out += struct.pack("<B", len(other)) + other

    temporary = OUTPUT.with_suffix(".tmp")
    temporary.write_bytes(out)
    temporary.replace(OUTPUT)
    print(f"{OUTPUT}: {len(places)} places, {len(regions)} regions, {len(out)} bytes, GeoNames of {retrieved}")


if __name__ == "__main__":
    main()
