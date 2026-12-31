#include <android/log.h>
#include <jni.h>
#include <string.h>

// ML Kit Translate 17.0.3 prints both input and output under "native" even
// in optimized APKs. Drop that tag inside this process before the first
// translator is created. Preserve other Android diagnostics.
static void privacy_logger(const struct __android_log_message *entry) {
    if (__builtin_available(android 30, *)) {
        if (!entry->tag || strcmp(entry->tag, "native") != 0)
            __android_log_logd_logger(entry);
    }
}

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *reserved) {
    if (__builtin_available(android 30, *)) __android_log_set_logger(privacy_logger);
    return JNI_VERSION_1_6;
}
