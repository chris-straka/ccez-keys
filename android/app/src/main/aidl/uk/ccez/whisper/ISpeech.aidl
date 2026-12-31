package uk.ccez.whisper;

/** Explicit binding to uk.ccez.whisper/.ModelsService, action uk.ccez.whisper.SPEECH. */
interface ISpeech {
    /** 0 available, 1 absent or unknown, 2 downloading. Never starts a download. */
    int state(String model);
    /** Optional warmup. No downloads, no fallback to a different model. */
    boolean prepare(String model);
    /**
     * 16 kHz mono signed PCM16 LE, up to 35 seconds for timing.
     * model = cohere-nano, cohere, or whisper. lang = ISO code or "" for auto.
     * timed returns JSON with model, lang, alignment (word or dtw), segments
     * [{t0,t1,text}] in milliseconds. Untimed returns plain UTF-8 text.
     * A null result means unavailable, unsupported or failed.
     */
    String hear(in ParcelFileDescriptor sound, String lang, String model, boolean timed);
}
