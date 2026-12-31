# English keyboard dictionary

`keys-words --english` combines the English Speller Database (ESDB) with
[chat abbreviations](../cli/data/en-chat.txt). It uses ESDB size 70,
variant level 1, with US, British and Canadian spellings. For competing
capitalizations it prefers ordinary words over names and abbreviations,
with capitals for `I` and `ID`.

- `data/words/en.txt` holds the 60,000 most common approved spellings.
  Each tab-separated rank is the original position in wordfreq v3.2,
  counting tokens with a letter from 1 in file order. Skipping a typo
  leaves a gap. The keyboard searches this list for similar words.
- `data/words/en-extra.txt` holds the remaining spellings in sorted order,
  including words missing from wordfreq. Each `=` line adds a lowercase
  spelling to exact lookup. These words can enter suggestions through
  local learning. Regular plurals that the [shared rule](../core/src/plural.rs)
  recognizes from an existing stem need no extra line.

Keys searches personal completions separately so even a rare word can
reach the bar. After two uses, a repeated word pair comes first, then
the word's own count. The wordfreq rank supplies the fallback for
unfamiliar words and ties. The dictionary and spelling rules still
determine which corrections are plausible.

## Rebuild

From the repository root with Rust, Python 3, SQLite, make, Git and curl installed,
run the following in a shell. Only regeneration needs the source downloads.

```sh
set -e
tmp=$(mktemp -d)
git clone https://github.com/en-wl/wordlist.git "$tmp/esdb"
git -C "$tmp/esdb" checkout --detach 92f7c7b7943e0f51d29a267cb5f402d5ed78f28b
make -C "$tmp/esdb"
(cd "$tmp/esdb" && ./scowl word-list 70 A,B,C,Z 1 --regions US,GB,CA) > "$tmp/esdb.txt"
curl -fsSL https://raw.githubusercontent.com/rspeer/wordfreq/v3.2/wordfreq/data/large_en.msgpack.gz -o "$tmp/large_en.msgpack.gz"
cargo run --locked --bin keys-words -- --english "$tmp/esdb.txt" "$tmp/large_en.msgpack.gz" data/words
cargo test --locked --bin keys-words
cargo test --locked --release -p ccez-keys-core --test typing
```

Ship the [ESDB notice](../data/words/ESDB-Copyright.txt) with the lists.
See [Credits](../CREDITS.md) for the source licenses.
