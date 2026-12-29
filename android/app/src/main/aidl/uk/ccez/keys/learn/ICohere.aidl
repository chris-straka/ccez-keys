package uk.ccez.keys.learn;

// Private to Keys. PCM16 mono at 16 kHz, one phrase per pipe.
interface ICohere {
    boolean prepare();
    String hear(in ParcelFileDescriptor sound, String lang);
}
