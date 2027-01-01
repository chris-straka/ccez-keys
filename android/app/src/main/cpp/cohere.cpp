#include <jni.h>
#include <transcribe.h>
#include <cstdint>
#include <cstring>
#include <vector>

// Only the private dictation service loads this library. Its binder serializes
// access to the session and frees it when the keyboard unbinds.
namespace {
transcribe_session * session = nullptr;
}

extern "C" JNIEXPORT jboolean JNICALL
Java_uk_ccez_keys_learn_CohereNative_open(JNIEnv * env, jobject, jstring path) {
    if (session) return true;
    static const bool quiet = [] {
        transcribe_log_set([](transcribe_log_level, const char *, void *) {}, nullptr);
        return true;
    }();
    const char * name = env->GetStringUTFChars(path, nullptr);
    if (!name) return false;
    transcribe_model_load_params model;
    transcribe_model_load_params_init(&model);
    model.backend = TRANSCRIBE_BACKEND_CPU;
    transcribe_session_params options;
    transcribe_session_params_init(&options);
    options.n_threads = 4;
    const auto result = transcribe_open(name, &model, &options, &session);
    env->ReleaseStringUTFChars(path, name);
    return result == TRANSCRIBE_OK;
}

extern "C" JNIEXPORT jbyteArray JNICALL
Java_uk_ccez_keys_learn_CohereNative_decode(JNIEnv * env, jobject, jbyteArray pcm, jstring lang) {
    const jsize size = env->GetArrayLength(pcm);
    if (!session || size <= 0 || size % 2 || size > 16000 * 2 * 600) return nullptr;
    try {
        std::vector<float> samples(size / 2);
        // Android records little-endian PCM16. Do not pin the Java heap during inference.
        jbyte * bytes = env->GetByteArrayElements(pcm, nullptr);
        if (!bytes) return nullptr;
        for (int i = 0; i < size; i += 2) {
            samples[i / 2] = (uint8_t(bytes[i]) + 256 * int(bytes[i + 1])) / 32768.0f;
        }
        env->ReleaseByteArrayElements(pcm, bytes, JNI_ABORT);

        transcribe_run_params params;
        transcribe_run_params_init(&params);
        params.language = env->GetStringUTFChars(lang, nullptr);
        if (!params.language) return nullptr;
        params.timestamps = TRANSCRIBE_TIMESTAMPS_NONE;
        params.transcript_style = TRANSCRIBE_TRANSCRIPT_STYLE_VERBATIM;
        const auto result = transcribe_run(session, samples.data(), size / 2, &params);
        env->ReleaseStringUTFChars(lang, params.language);
        if (result != TRANSCRIBE_OK || transcribe_was_truncated(session)) return nullptr;

        // Standard UTF-8, including supplementary characters, not JNI's modified UTF-8.
        const char * text = transcribe_full_text(session);
        if (!text) return nullptr;
        const auto n = static_cast<jsize>(std::strlen(text));
        auto output = env->NewByteArray(n);
        if (output) env->SetByteArrayRegion(output, 0, n, reinterpret_cast<const jbyte *>(text));
        return output;
    } catch (...) {
        return nullptr;
    }
}

extern "C" JNIEXPORT void JNICALL
Java_uk_ccez_keys_learn_CohereNative_close(JNIEnv *, jobject) {
    transcribe_session_free(session);
    session = nullptr;
}
