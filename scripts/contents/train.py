#!/usr/bin/env python3
"""Learns what tells documents, receipts, handwriting and illustrations from other photos in the embeddings of smart
search, and writes the rule the server uses.

    python3 -m venv venv
    venv/bin/pip install -r scripts/contents/requirements.txt
    venv/bin/python -I scripts/contents/train.py fetch <work>
    venv/bin/python -I scripts/contents/train.py embed <work> <elea-ml> <siglip2-b16-224-visual-int8.onnx>
    venv/bin/python -I scripts/contents/train.py learn <work>

`fetch` downloads the photos of photos.tsv, slowly, as it goes to servers others need too; those that are gone since are
left out. `embed` needs ORT_DYLIB_PATH, as the server does. `learn` writes siglip2.rs and siglip2-examples.bin.

sources.tsv says where the photos are from and under which licence. photos.tsv says for each what it shows, by eye: `D`
document, `R` receipt, `H` handwriting, `I` illustration. What is doubtful, such as a filled-in form as handwriting, is
in a column of its own; it neither teaches nor counts. A photo's part is a fold of the training photos, 0 to 4, or that
it is held out: `held-out`, or `held-out-shared` when others of the same photographer teach. Those held out were
labelled before any rule had seen them, but for wild-omr: its forms were first taken for no documents, which was put
right after the first result. They are there to measure a rule: whoever changes it after looking at the result needs new
ones.
"""

import base64
import csv
import hashlib
import io
import json
import os
import re
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
RULE = HERE.parents[1] / "crates/server/src/search/contents"
CLASSES = "DRHI"
NAMES = ["documents", "receipts", "handwriting", "illustrations"]
MODEL = "siglip2-b16-224-int8-v1"
# Raised with every change of the rule, so servers look at all photos again.
VERSION = 1
DIMENSIONS = 768
# A photo as the server embeds it: its thumbnail.
THUMBNAIL = {"side": 512, "quality": 82}
AGENT = {"User-Agent": "dataset-fetch/1.0"}
# Rather leave a photo out than sort it wrongly.
MIN_PRECISION = 0.99
MAX_EVERYDAY_WRONG = 1


def photos():
    with open(HERE / "photos.tsv", newline="") as file:
        return list(csv.DictReader(file, delimiter="\t"))


def get(url, headers=None):
    request = urllib.request.Request(url, headers=AGENT | (headers or {}))
    for wait in (30, 120, 0):
        try:
            with urllib.request.urlopen(request, timeout=120) as response:
                return response.read()
        except urllib.error.HTTPError as error:
            if error.code != 429 or not wait:
                raise
            time.sleep(wait)


class Ranges(io.RawIOBase):
    """A file on a server, of which only what is read is downloaded."""

    def __init__(self, url):
        request = urllib.request.Request(url, method="HEAD", headers=AGENT)
        with urllib.request.urlopen(request, timeout=120) as response:
            self.url, self.size, self.at = response.url, int(response.headers["Content-Length"]), 0

    def seekable(self):
        return True

    def readable(self):
        return True

    def tell(self):
        return self.at

    def seek(self, offset, whence=0):
        self.at = (0, self.at, self.size)[whence] + offset
        return self.at

    def readinto(self, buffer):
        end = min(self.at + len(buffer), self.size)
        if end <= self.at:
            return 0
        data = get(self.url, {"Range": f"bytes={self.at}-{end - 1}"})
        buffer[: len(data)] = data
        self.at += len(data)
        return len(data)


def of_archive(url):
    def take(wanted):
        archive = zipfile.ZipFile(io.BufferedReader(Ranges(url), 1 << 20))
        for name in wanted:
            yield name, archive.read(name)

    return take


def of_rows(dataset):
    """The pictures of a dataset on Hugging Face, named by the split and the number of the row."""

    def take(wanted):
        for name in wanted:
            split, row = name.split("/")
            query = {"dataset": dataset, "config": "default", "split": split, "offset": row, "length": 1}
            address = "https://datasets-server.huggingface.co/rows?" + urllib.parse.urlencode(query)
            values = json.loads(get(address))["rows"][0]["row"].values()
            yield name, get(next(value["src"] for value in values if isinstance(value, dict) and "src" in value))
            time.sleep(1)

    return take


def of_open_images(wanted):
    for name in wanted:
        try:
            yield name, get(f"https://s3.amazonaws.com/open-images-dataset/{name}.jpg")
        except urllib.error.HTTPError as error:
            print(name, error)


def of_commons(wanted):
    """The files of Wikimedia Commons with these page ids, at a width of 1920 pixels."""
    wanted = list(wanted)
    for start in range(0, len(wanted), 50):
        query = {
            "action": "query",
            "pageids": "|".join(wanted[start : start + 50]),
            "prop": "imageinfo",
            "iiprop": "url",
            "iiurlwidth": 1920,
            "format": "json",
            "formatversion": 2,
            "maxlag": 5,
        }
        pages = json.loads(get("https://commons.wikimedia.org/w/api.php?" + urllib.parse.urlencode(query)))
        for page in pages["query"]["pages"]:
            if "imageinfo" not in page:
                print("gone", page["pageid"])
                continue
            time.sleep(4)
            yield str(page["pageid"]), get(page["imageinfo"][0]["thumburl"])


def of_films(wanted):
    """The sixtieth frame of each film, a paper on a desk."""
    wanted, frames = set(wanted), {}
    url = "https://github.com/jchazalon/smartdoc15-ch1-dataset/releases/download/v2.0.0/frames.tar.gz"
    with urllib.request.urlopen(urllib.request.Request(url, headers=AGENT), timeout=120) as response:
        with tarfile.open(fileobj=response, mode="r|gz") as archive:
            for entry in archive:
                if not entry.isfile() or not entry.name.endswith((".jpeg", ".jpg")):
                    continue
                background, paper = entry.name.split("/")[-3:-1]
                film = f"{paper}-{background}"
                frames[film] = frames.get(film, 0) + 1
                if frames[film] == 60 and film in wanted:
                    yield film, archive.extractfile(entry).read()


SOURCES = {
    "everyday": of_open_images,
    "open-images": of_open_images,
    "commons": of_commons,
    "smartdoc-2015": of_films,
    "smartdoc-qa": of_archive("https://zenodo.org/api/records/5293201/files/Dataset%20SmartDoc-QA.zip/content"),
    "wild-omr": of_archive("https://zenodo.org/api/records/21710005/files/wild-omr-release.zip/content"),
    "gnhk": of_rows("radhakrishnadeshpande/gnhk-pagelevel"),
    "doclaynet": of_rows("docling-project/DocLayNet-v1.2"),
    "cord": of_rows("naver-clova-ix/cord-v2"),
}


def place(work, source, photo):
    return work / source / (re.sub(r"[^\w.-]", "_", photo) + ".jpg")


def fetch(work):
    from PIL import Image, ImageOps

    for source, take in SOURCES.items():
        (work / source).mkdir(parents=True, exist_ok=True)
        wanted = [row["photo"] for row in photos() if row["source"] == source]
        missing = [photo for photo in wanted if not place(work, source, photo).exists()]
        for photo, data in take(missing) if missing else ():
            picture = ImageOps.exif_transpose(Image.open(io.BytesIO(data))).convert("RGB")
            picture.thumbnail((2048, 2048), Image.Resampling.LANCZOS)
            picture.save(place(work, source, photo), quality=90)
        print(source, sum(place(work, source, photo).exists() for photo in wanted), "of", len(wanted), flush=True)


def embed(work, program, model):
    """Embeds every photo as the server does, by the same process."""
    from PIL import Image

    weights = {"path": str(Path(model).resolve()), "sha256": hashlib.sha256(Path(model).read_bytes()).hexdigest()}
    environment = os.environ | {"ORT_DISABLE_TELEMETRY": "1"}
    pipes = {"stdin": subprocess.PIPE, "stdout": subprocess.PIPE}
    process = subprocess.Popen([program, "--threads", "4"], env=environment, **pipes)
    known = vectors(work)
    with tempfile.TemporaryDirectory() as folder, open(work / "vectors.jsonl", "a") as out:
        thumbnail = Path(folder) / "thumbnail.jpg"
        for number, row in enumerate(photos()):
            key = f"{row['source']}/{row['photo']}"
            path = place(work, row["source"], row["photo"])
            if key in known or not path.exists():
                continue
            with Image.open(path) as picture:
                picture.thumbnail((THUMBNAIL["side"], THUMBNAIL["side"]), Image.Resampling.LANCZOS)
                picture.save(thumbnail, quality=THUMBNAIL["quality"])
            call = {"type": "embedImage", "model": weights, "image": str(thumbnail)}
            frame = json.dumps({"id": number, "call": call}).encode()
            process.stdin.write(struct.pack(">I", len(frame)) + frame)
            process.stdin.flush()
            (size,) = struct.unpack(">I", process.stdout.read(4))
            outcome = json.loads(process.stdout.read(size))["outcome"]
            if outcome["type"] != "embedding":
                sys.exit(f"{key}: {outcome}")
            vector = base64.b64encode(struct.pack(f"<{DIMENSIONS}e", *outcome["values"])).decode()
            out.write(json.dumps({"photo": key, "vector": vector}) + "\n")
    process.stdin.close()
    process.wait()


def vectors(work):
    import numpy

    path, known = work / "vectors.jsonl", {}
    for line in path.read_text().splitlines() if path.exists() else ():
        entry = json.loads(line)
        known[entry["photo"]] = numpy.frombuffer(base64.b64decode(entry["vector"]), dtype="<f2")
    return known


def classifier():
    from sklearn.linear_model import LogisticRegression

    return LogisticRegression(alpha=0.1, max_iter=5000, class_weight={0: 1, 1: 3})


def learn(work):
    import numpy

    known = vectors(work)
    rows = [row for row in photos() if f"{row['source']}/{row['photo']}" in known]
    print(len(rows), "of", len(photos()), "photos")
    raw = numpy.array([known[f"{row['source']}/{row['photo']}"] for row in rows], dtype=float)
    x = raw / numpy.linalg.norm(raw, axis=1, keepdims=True)
    part = numpy.array([row["part"] for row in rows])
    everyday = numpy.array([row["source"] == "everyday" for row in rows])
    held_out = numpy.char.startswith(part, "held-out")
    rules, correct = [], numpy.ones(len(rows), dtype=bool)
    for letter, name in zip(CLASSES, NAMES):
        shows = numpy.array([letter in row["shows"] for row in rows])
        clear = numpy.array([letter not in row["doubtful"] for row in rows])
        teaches = clear & ~held_out
        # Every training photo is scored by what the photos of the other folds taught.
        scores = numpy.full(len(rows), numpy.nan)
        for fold in "01234":
            others = teaches & (part != fold)
            rule = classifier().fit(x[others], shows[others])
            scores[part == fold] = rule.decision_function(x[part == fold])
        threshold = threshold_of(scores[teaches], shows[teaches], everyday[teaches])
        print(f"\n{name}: from {threshold:.2f} on\n  {'training, by the other folds':36}", end="")
        report(scores >= threshold, shows, teaches, clear, ~held_out, everyday)
        rule = classifier().fit(x[teaches], shows[teaches])
        weights, bias = rule.coef_[0].round(4), round(float(rule.intercept_[0]) - threshold, 4)
        rules.append((weights, bias))
        taken = x @ weights + bias > 0
        correct &= taken == shows
        for text, which in [("held out", held_out), ("  of photographers not in training", part == "held-out")]:
            print(f"  {text:36}", end="")
            report(taken, shows, clear & which, clear, which, everyday)
        for source in sorted({row["source"] for row, out in zip(rows, held_out & shows & clear) if out}):
            here = numpy.array([row["source"] == source for row in rows]) & held_out & shows & clear
            print(f"    {source:34}found {(taken & here).sum()} of {here.sum()}")
    write(rules, raw, rows, correct & held_out)


def threshold_of(scores, shows, everyday):
    """The lowest score from which on nearly all are right, and never below what the classifier itself says."""
    for threshold in sorted(scores[shows]):
        taken = scores >= threshold
        wrong = taken & ~shows
        if 1 - wrong.sum() / taken.sum() >= MIN_PRECISION and (wrong & everyday).sum() <= MAX_EVERYDAY_WRONG:
            return max(float(threshold), 0.0)
    sys.exit("no threshold is good enough")


def report(taken, shows, counted, clear, which, everyday):
    found, wrong = (taken & shows & counted).sum(), taken & ~shows & counted
    print(
        f"found {found} of {(shows & counted).sum()}, wrong {wrong.sum()} of {(~shows & counted).sum()}",
        f"(everyday photos {(wrong & everyday).sum()} of {(~shows & counted & everyday).sum()}),",
        f"doubtful ones taken {(taken & ~clear & which).sum()} of {(~clear & which).sum()}",
    )


def write(rules, raw, rows, correct):
    lines = [
        "//! Written by `scripts/contents/train.py`.",
        "",
        '#![expect(clippy::approx_constant, reason = "some weights happen to be close to a constant")]',
        "",
        "use super::{ContentRule, Linear};",
        "",
        "pub const SIGLIP2: ContentRule = ContentRule {",
        f'    id: "{MODEL}/{VERSION}",',
        "    classes: [",
    ]
    for weights, bias in rules:
        lines += ["        Linear {", "            weights: &["]
        lines += ["                " + ", ".join(repr(float(w)) for w in weights) + ","]
        lines += ["            ],", f"            bias: {bias!r},", "        },"]
    lines += ["    ],", "};", ""]
    path = RULE / "siglip2.rs"
    path.write_text("\n".join(lines))
    subprocess.run(["rustfmt", "--edition", "2024", "--config-path", RULE.parents[4], path], check=True)

    # A clear photo of each class and one of none, which the server tests the rule on.
    examples = []
    for shown in [*CLASSES, ""]:
        clear = (i for i, row in enumerate(rows) if row["shows"] == shown and not row["doubtful"] and correct[i])
        examples.append(raw[next(clear)].astype("<f2").tobytes())
    (RULE / "siglip2-examples.bin").write_bytes(b"".join(examples))


COMMANDS = {"fetch": (fetch, 1), "embed": (embed, 3), "learn": (learn, 1)}

if __name__ == "__main__":
    command, count = COMMANDS.get(sys.argv[1] if len(sys.argv) > 1 else "", (None, 0))
    if command is None or len(sys.argv) != 2 + count:
        sys.exit(__doc__)
    command(Path(sys.argv[2]), *sys.argv[3:])
