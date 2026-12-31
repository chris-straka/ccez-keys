package uk.ccez.whisper;

/** Call off the main thread. State codes: 0 ready, 1 missing/failed, 2 downloading, -1 unsupported/denied. */
interface ITranslation {
    int state(String language);
    /** Start a missing download and return its state without waiting for the network. */
    int request(String language, boolean wifiOnly);
    /** Local only. At most 65,536 UTF-16 units. Null on error or missing model. */
    @nullable String translate(String text, String from, String to);
}
