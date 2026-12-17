"""Rebuild the Chinese inspector from Unihan 17 and Make Me a Hanzi.

python3 scripts/inspect-data.py CACHE_DIR
The APK needs only the resulting tables and the notices beside them.
"""
import gzip
import hashlib
import json
from collections import defaultdict
from pathlib import Path
import sys
from urllib.request import urlretrieve
from zipfile import ZipFile

CACHE = Path(sys.argv[1])
CACHE.mkdir(parents=True, exist_ok=True)
OUT = Path(__file__).resolve().parents[1] / "android/app/src/main/assets/inspect"
HANZI = "https://raw.githubusercontent.com/skishore/makemeahanzi/bddc96d41bef78427ed0e034e9f7e31d71fd1b92/"


def source(url, sha):
    path = CACHE / url.split("/")[-1]
    if not path.exists():
        urlretrieve(url, path)
    if hashlib.sha256(path.read_bytes()).hexdigest() != sha:
        raise ValueError(path)
    return path


# Pages keep a lookup small and let the keyboard discard infrequently used data.
def write_pages(name, notice, rows):
    pages = defaultdict(list)
    for char, fields in sorted(rows.items()):
        cleaned = [field.strip() for field in fields]
        assert all(not any(c in field for c in "\r\n\t") for field in cleaned)
        pages[ord(char) >> 12].append("\t".join([char, *cleaned]))
    for number, lines in pages.items():
        data = "\n".join(["# " + notice, *lines, ""]).encode()
        with (OUT / f"{name}{number}.bin").open("wb") as out:
            with gzip.GzipFile(filename="", fileobj=out, mode="wb", mtime=0) as z:
                z.write(data)
    print(name, len(rows))


# Fields after the glyph: first Mandarin reading, gloss, radical, stroke
# count, components in writing order, meaning component, sound component.
entries = defaultdict(lambda: [""] * 7)
dictionary = source(HANZI + "dictionary.txt", "744bb05d5b0742e9ee35c37791f94d56a173349b3367569e7ca11e510364d203")
for line in dictionary.read_text().splitlines():
    d = json.loads(line)
    char = d["character"]
    parts = "".join(c for c in d["decomposition"] if not 0x2ff0 <= ord(c) <= 0x2fff)
    if "？" in parts or char in parts:
        parts = ""
    etymology = d.get("etymology", {})
    entries[char] = [(d["pinyin"] or [""])[0], d.get("definition", ""), d["radical"],
                     str(len(d.get("matches") or []) or ""), parts,
                     etymology.get("semantic", ""), etymology.get("phonetic", "")]

unihan = source("https://www.unicode.org/Public/17.0.0/ucd/Unihan.zip", "f7a48b2b545acfaa77b2d607ae28747404ce02baefee16396c5d2d7a8ef34b5e")
with ZipFile(unihan) as z:
    for file in ("Unihan_Readings.txt", "Unihan_IRGSources.txt"):
        for line in z.read(file).decode().splitlines():
            if not line.startswith("U+"):
                continue
            code, prop, value = line.split("\t")
            c = chr(int(code[2:], 16))
            if not 0x3400 <= ord(c) <= 0x9fff:
                continue
            if prop == "kMandarin" and not entries[c][0]:
                entries[c][0] = value.split()[0]
            if prop == "kDefinition" and not entries[c][1]:
                entries[c][1] = value
            if prop == "kTotalStrokes" and not entries[c][3]:
                entries[c][3] = value.split()[0]

write_pages("han", "Unihan and Make Me a Hanzi dictionary, selected and reformatted for Keys, 2026-12-16. See NOTICE.txt.", entries)

graphics = source(HANZI + "graphics.txt", "a28c478b5178e98f67f510b2d52fde08a69dc664654ef43498253b9b764d46ee")
paths = {}
with graphics.open() as source_file:
    for line in source_file:
        g = json.loads(line)
        # The baseline sits 900 units below the top of the 1024-unit square.
        paths[g["character"]] = [" ".join(f"{x},{900-y}" for x, y in stroke) for stroke in g["medians"]]
write_pages("strokes", "Make Me a Hanzi stroke medians only, y-axis flipped for Keys, 2026-12-16. See ARPHICPL.TXT.", paths)
