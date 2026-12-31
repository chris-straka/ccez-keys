# Credits

ccez-keys is MIT (LICENSE). It ships data from:

- [English Speller Database](https://github.com/en-wl/wordlist/tree/92f7c7b7943e0f51d29a267cb5f402d5ed78f28b)
  by Kevin Atkinson, copyright 2000–2026. Keys combines US, British and
  Canadian spellings with its own chat abbreviations. See the
  [ESDB notice](data/words/ESDB-Copyright.txt) and [build details](docs/english.md).
- [wordfreq v3.2](https://github.com/rspeer/wordfreq/tree/v3.2) by Robyn Speer
  supplies the ranks in `data/words/en.txt` and the word lists for most
  other languages. These adaptations use [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
  The English spelling list in `en-extra.txt` contains no wordfreq ranks.
- **Wiktionary** through kaikki.org, CC BY-SA 4.0: German capitals and ß
  in `data/words/de.txt`. https://kaikki.org
- **FrequencyWords** by Hermit Dave, from OpenSubtitles 2018, CC BY-SA 4.0:
  `data/words/th.txt` and `hy.txt`. https://github.com/hermitdave/FrequencyWords
- **JMdict** (EDRDG) and **CC-CEDICT**, CC BY-SA 4.0: the Japanese and Chinese
  converters, built on the phone from ccez-lang-core's dictionaries.

## Next words

`data/next/<lang>.txt`: which words tend to follow which, counted by
`keys-next` from [Tatoeba](https://tatoeba.org)'s sentences (CC BY 2.0 FR).
Tatoeba's stock names (Tom, Mary and others) are left out.

## Joined words

`data/joined/<lang>.txt`: words written with a hyphen or an apostrophe
(donnez-moi, peut-être, dell'acqua, что-то), which wordfreq splits apart,
and the pieces each language joins to any word, counted by `keys-joined`
from [Tatoeba](https://tatoeba.org)'s sentences (CC BY 2.0 FR).


## Desktop app (Linux and Windows)

- Translation models: Mozilla's [Firefox Translations](https://github.com/mozilla/firefox-translations-models)
  models (MPL-2.0), unchanged, served from this repo's `models-firefox-1`
  release (`scripts/tools desktop-models`), run by
  [fxtranslate](https://github.com/gregtatum/translations) (MPL-2.0).
- Flags in `desktop/assets/flags/`: [Twemoji](https://github.com/jdecked/twemoji)
  graphics (CC-BY 4.0), copyright Twitter, Inc. and other contributors.

## Character parts (desktop screen words)

- `data/han.tsv` (from ccez-tube): each common Han character's parts from
  **cjk-decomp** (Gavin Grover, fork by Aaron Madlon-Kay), MIT, and
  **Unihan** (Unicode 17.0.0), © Unicode, Inc., Unicode License V3.

## Japanese word cards

`scripts/tools card-furigana` groups the multi-part readings from
[JmdictFurigana](https://github.com/Doublevil/JmdictFurigana) by Doublevil
into pages for offline lookup. The data come from JMdict, copyright
the Electronic Dictionary Research and Development Group, via Launcher.
The [packaged notice](android/app/src/main/assets/licences/furigana.txt)
includes the source revision and CC BY-SA 4.0 licence.

## Android Inspect

`scripts/tools inspect-data` builds the tables under `android/app/src/main/assets/inspect/`.
Each data set keeps its own licence. The app includes the licence texts there.

- Readings and stroke counts include [Unihan 17](https://www.unicode.org/Public/17.0.0/ucd/Unihan.zip),
  © 1991–2026 Unicode, Inc., Unicode License V3.
- [Make Me a Hanzi](https://github.com/skishore/makemeahanzi/tree/bddc96d41bef78427ed0e034e9f7e31d71fd1b92)
  supplies readings, glosses, radicals, components and roles from
  `dictionary.txt` (LGPL 3 or later, see `NOTICE.txt`). The separate
  stroke tables retain the medians from `graphics.txt` with the vertical
  axis flipped (Arphic Public License, see `ARPHICPL.TXT`).

## Menu bar icon (macOS)

- `desktop/assets/menubar-feather-16.png` / `-32.png`: status bar feather from
  [p0deje/Maccy](https://github.com/p0deje/Maccy) (flipped vertically), MIT,
  © 2025 Alex Rodionov (`desktop/assets/MACCY-LICENSE`).
