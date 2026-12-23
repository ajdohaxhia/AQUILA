#include "AutoTuneEngine.h"

struct LemonTune {
    snaptune::AutoTuneEngine engine;
    snaptune::EngineSettings settings;
    float left[256]{}, right[256]{};
    double histogram[12]{};
    double voiced = 0;
    double sampleRate;

    explicit LemonTune(double rate) : sampleRate(rate) {
        settings.mode = snaptune::LatencyMode::live;
        settings.voice = snaptune::VoiceType::instrument;
        engine.setSettings(settings);
        engine.prepare(rate, 2);
    }
};

struct LemonPitch {
    float input, output;
    int32_t target;
    uint32_t flags;
};

extern "C" {
void* lemon_tune_new(double rate) noexcept {
    try { return new LemonTune(rate); } catch (...) { return nullptr; }
}
void lemon_tune_delete(void* p) noexcept { delete static_cast<LemonTune*>(p); }
void lemon_tune_reset(void* p) noexcept { static_cast<LemonTune*>(p)->engine.reset(); }
void lemon_tune_clear_learning(void* p) noexcept {
    auto& t = *static_cast<LemonTune*>(p);
    std::fill_n(t.histogram, 12, 0.0);
    t.voiced = 0;
}
void lemon_tune_stats(void* p, double* out) noexcept {
    auto& t = *static_cast<LemonTune*>(p);
    std::copy_n(t.histogram, 12, out);
    out[12] = t.voiced / t.sampleRate;
}
int lemon_tune_latency(void* p) noexcept { return static_cast<LemonTune*>(p)->engine.getLatencySamples(); }
void lemon_tune_process(void* p, float* interleaved, int frames, float strength,
                        int key, int scale, int voice, bool learn, LemonPitch* pitch) noexcept {
    auto& t = *static_cast<LemonTune*>(p);
    t.settings.voice = voice == 1 ? snaptune::VoiceType::soprano : snaptune::VoiceType::lowMale;
    t.settings.key = std::clamp(key, 0, 11);
    t.settings.scale = static_cast<snaptune::Scale>(std::clamp(scale, 0, 12));
    t.settings.amount = std::clamp(strength, 0.0f, 1.0f);
    t.settings.retuneMs = 200.0f * (1.0f - strength) * (1.0f - strength);
    t.settings.humanize = 0.5f * (1.0f - strength);
    t.engine.setSettings(t.settings);
    t.engine.setFrameCapture(learn || pitch != nullptr);

    for (int offset = 0; offset < frames; offset += 256) {
        const int n = std::min(256, frames - offset);
        for (int i = 0; i < n; ++i) {
            t.left[i] = interleaved[2 * (offset + i)];
            t.right[i] = interleaved[2 * (offset + i) + 1];
        }
        float* channels[] = {t.left, t.right};
        t.engine.process(channels, 2, 0, n);
        if (learn || pitch != nullptr) {
            snaptune::PitchFrame captured[8];
            const int count = t.engine.popFrames(captured, 8);
            for (int i = 0; i < count; ++i) {
                const auto& frame = captured[i];
                const bool voiced = frame.voiced && std::isfinite(frame.inputNote)
                    && std::isfinite(frame.outputNote);
                if (learn && voiced) {
                    const int note = snaptune::pitchClass(static_cast<int>(std::lround(frame.inputNote)));
                    const int hop = t.engine.frameHopSamples();
                    t.histogram[note] += hop;
                    t.voiced += hop;
                }
                if (pitch != nullptr)
                    *pitch = {frame.inputNote, frame.outputNote, frame.targetNote, voiced ? 3u : 1u};
            }
        }
        if (strength > 0.0f) {
            for (int i = 0; i < n; ++i) {
                interleaved[2 * (offset + i)] = t.left[i];
                interleaved[2 * (offset + i) + 1] = t.right[i];
            }
        }
    }
}
}
