// Trigon's Rust core (crates/trigon/src/ffi.rs). Call everything from the main thread, with the
// pointer trigon_new returned, and nothing after trigon_free. Strings are UTF-8, NUL-terminated,
// and only need to live for the call. Positions are in points from the view's top-left.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct Trigon Trigon;

// Pointer sources.
enum { TRIGON_FINGER = 0, TRIGON_PENCIL = 1, TRIGON_INDIRECT = 2 };
// Pointer phases.
enum { TRIGON_HOVER = 0, TRIGON_DOWN = 1, TRIGON_MOVE = 2, TRIGON_UP = 3, TRIGON_CANCEL = 4, TRIGON_LEAVE = 5 };
// Gesture phases (trigon_pan).
enum { TRIGON_GESTURE_START = 0, TRIGON_GESTURE_MOVE = 1, TRIGON_GESTURE_END = 2, TRIGON_GESTURE_CANCEL = 3 };
// Modifier bits.
enum { TRIGON_SHIFT = 1, TRIGON_CONTROL = 2, TRIGON_OPTION = 4, TRIGON_COMMAND = 8 };
// Apple Pencil actions.
enum { TRIGON_PENCIL_SWITCH_PREVIOUS = 0, TRIGON_PENCIL_SHOW_PALETTE = 1 };
// trigon_frame result bits.
enum { TRIGON_WANTS_KEYBOARD = 1 };

// `layer` is the view's CAMetalLayer (kept alive until trigon_free). NULL if no GPU would start.
Trigon *trigon_new(void *layer, uint32_t width_px, uint32_t height_px, float scale);
void trigon_free(Trigon *t);
void trigon_resize(Trigon *t, uint32_t width_px, uint32_t height_px, float scale);
void trigon_set_safe_area(Trigon *t, float top, float left, float bottom, float right);
// How far the software keyboard covers the view from the bottom, in points (0: hidden). The
// interface lays out above it.
void trigon_set_keyboard(Trigon *t, float height);
// Fingers navigate (orbit) and only the pencil draws and picks.
void trigon_set_pencil_only(Trigon *t, bool on);
void trigon_pointer(Trigon *t, uint32_t source, uint32_t phase, float x, float y);
void trigon_pan(Trigon *t, float dx, float dy, uint32_t phase);
// A touch held in place: a right click at (x, y) for context menus. Send TRIGON_CANCEL for the
// touch's own press first.
void trigon_secondary_click(Trigon *t, float x, float y);
void trigon_zoom(Trigon *t, float factor);
// Two fingers' twist: radians since the last call, clockwise on screen.
void trigon_rotate(Trigon *t, float radians);
void trigon_text(Trigon *t, const char *text);
void trigon_paste(Trigon *t, const char *text);
// `name` is egui's key name: "Escape", "Enter", "Tab", "ArrowLeft", "A", "1"…
void trigon_key(Trigon *t, const char *name, bool pressed, uint32_t modifiers);
void trigon_modifiers(Trigon *t, uint32_t modifiers);
void trigon_pencil_action(Trigon *t, uint32_t action);
bool trigon_needs_frame(Trigon *t);
uint32_t trigon_frame(Trigon *t);
// Copied text into `buf` (at most `len` bytes with the NUL). Returns its length, 0 if none; if
// that is >= len nothing was written and the text waits for a call with a larger buffer.
size_t trigon_take_clipboard(Trigon *t, char *buf, size_t len);
// The next document picker to show, as JSON {"id":1,"kind":"open"|"save","name":"…","extensions":["png"]},
// copied like trigon_take_clipboard. "save" asks for a folder to write `name` into.
size_t trigon_take_picker(Trigon *t, char *buf, size_t len);
// Answer picker `id` with a file path, or NULL if the user cancelled.
void trigon_picker_done(Trigon *t, uint64_t id, const char *path);
// Save changed preferences now (the app is moving to the background).
void trigon_save_prefs(Trigon *t);

// Render the document at `input` to the PNG `output` with Trigon's path tracer, without a window
// (the app launched with --render). 0 for width, height or samples takes the defaults. A JSON
// report (times, or the error) goes to `output` + ".json". Blocks: call it off the main thread.
bool trigon_render_file(const char *input, const char *output, uint32_t width, uint32_t height, uint32_t samples);
