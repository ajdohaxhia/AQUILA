/*
 * Copyright (C) 2026 Michael Lane
 * SPDX-License-Identifier: GPL-3.0-or-later
 * This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio
 */

#include "solaris.h"

extern "C" {
sol::Engine *ml_ambient_create() { return new sol::Engine(); }
void ml_ambient_destroy(sol::Engine *engine) { delete engine; }
void ml_ambient_prepare(sol::Engine *engine, double rate) { engine->prepare(rate); }
void ml_ambient_set(sol::Engine *engine, int index, float value) { engine->set(index, value); }
void ml_ambient_note(sol::Engine *engine, int note, float velocity, bool plate, bool on) {
    if (on) engine->noteOn(note, velocity, plate);
    else engine->noteOff(note, plate);
}
void ml_ambient_all_notes_off(sol::Engine *engine) { engine->allNotesOff(); }
void ml_ambient_panic(sol::Engine *engine) { engine->panic(); }
void ml_ambient_bend(sol::Engine *engine, float value) { engine->bend(value); }
void ml_ambient_wheel(sol::Engine *engine, float value) { engine->modWheel(value); }
void ml_ambient_clock(sol::Engine *engine, double tempo, double beat, bool playing) {
    engine->tempo(tempo);
    engine->position(beat, playing);
}
void ml_ambient_render(sol::Engine *engine, float *left, float *right, int frames) {
    engine->render(left, right, frames);
}
float ml_ambient_voice(const sol::Engine *engine, int index) { return engine->voiceLevel(index); }
float ml_ambient_orbit(const sol::Engine *engine) { return engine->light(); }
float ml_ambient_lfo(const sol::Engine *engine, int index) { return engine->lfo(index); }
int ml_ambient_step(const sol::Engine *engine) { return engine->seqStep(); }
int ml_ambient_param_count() { return sol::NPARAMS; }
const char *ml_ambient_param_id(int index) { return sol::PARAMS[index].id; }
const char *ml_ambient_param_name(int index) { return sol::PARAMS[index].name; }
int ml_ambient_param_kind(int index) { return sol::PARAMS[index].kind; }
float ml_ambient_param_max(int index) { return sol::paramMax(index); }
float ml_ambient_param_default(int index) { return sol::PARAMS[index].def; }
const char *ml_ambient_param_choice(int index, int choice) { return sol::PARAMS[index].choices[choice]; }
void ml_ambient_param_text(int index, float value, char *out, int bytes) {
    sol::paramText(index, value, out, bytes);
}
const char *ml_ambient_fx_label(int program, int axis) { return sol::fxLabel(program, axis); }
int ml_ambient_preset_count() { return sol::numPresets(); }
const char *ml_ambient_preset_name(int index) { return sol::presetName(index); }
void ml_ambient_preset(int index, float *out) { sol::presetValues(index, out); }
}
