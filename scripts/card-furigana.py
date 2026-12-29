"""Build the offline word-card index from Launcher's JmdictFurigana export.

python3 scripts/card-furigana.py ../ccez-launcher/app/src/main/assets/letter-readings.tsv.gz
Source revision and data licence in assets/licences/furigana.txt.
"""
import gzip
from pathlib import Path
import struct
import sys

# One small gzip page per low byte of the initial character. Sorting puts
# similar compounds together for compression. Omit the character glosses.
pages = [[] for _ in range(256)]
with gzip.open(sys.argv[1], "rt", encoding="utf8") as src:
    for line in src:
        word, reading, *parts = line.rstrip("\n").split("\t")
        if not parts:
            continue
        assert len(parts) % 2 == 0 and "".join(parts[::2]) == word
        assert "".join(rt or text for text, rt in zip(parts[::2], parts[1::2])) == reading
        pages[ord(word[0]) % 256].append(line)

dest = Path(__file__).resolve().parents[1] / "android/app/src/main/assets/furigana.bin"
with dest.open("wb") as out:
    # Absolute offsets, including the end of the last page.
    out.seek(4 * (len(pages) + 1))
    offsets = [out.tell()]
    for page in pages:
        with gzip.GzipFile(fileobj=out, mode="wb", filename="", mtime=0) as block:
            block.write("".join(sorted(page)).encode())
        offsets.append(out.tell())
    out.seek(0)
    for offset in offsets:
        out.write(struct.pack(">I", offset))
print(sum(map(len, pages)), "readings")
