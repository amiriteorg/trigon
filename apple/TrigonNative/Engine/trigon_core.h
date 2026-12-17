// Trigon's engine (crates/trigon-core, src/ffi.rs) for the native app. Strings in are UTF-8;
// strings out are JSON, {"ok": ...} or {"error": "..."}, freed with tc_string_free. One thread at
// a time per core: the Swift side keeps it in an actor.
#pragma once
#include <stdbool.h>
#include <stdint.h>

typedef struct Core TcCore;
typedef struct TcScene TcScene;
typedef struct TcLiveTrace TcLiveTrace;

typedef struct {
    const char *name;
    const float *positions;   // x, y, z per vertex (mm)
    const float *normals;     // x, y, z per vertex
    uint32_t vertex_count;
    const uint32_t *indices;  // three per triangle, counter-clockwise from outside
    uint32_t index_count;
    const uint32_t *tri_face; // B-rep face per triangle
    const float *edge_points; // two points (six floats) per segment
    const uint32_t *edge_ids; // B-rep edge per segment
    uint32_t segment_count;
    float color[3];           // linear RGB
    float metallic;           // 0 plastic, 1 metal
    float roughness;          // 0 mirror, 1 matte
    const float *values;
    const float *motion;       // a shown mode's movement, x, y, z per vertex; null if none
    float ior;                 // index of refraction (1.5 plastic, 1.52 glass)
    float transmission;        // 0 opaque, 1 clear glass
    float clearcoat;           // 0 none, 1 lacquer coat
    float clearcoat_roughness; // 0 mirror coat, 1 matte coat
    float emission[3];         // emitted light, linear RGB
    uint32_t tex_kind;         // 0 none, 1 brushed, 2 noise, 3 wood, 4 stone, 5 fabric, 6 leather
    float tex[4];              // procedural texture parameters
} TcBody;

typedef struct {
    float corners[12];        // bottom-left, bottom-right, top-right, top-left: x, y, z each (mm)
    float opacity;
    uint32_t width;
    uint32_t height;
    const uint8_t *rgba;      // width * height * 4 bytes, rows from the top
    const float *cover;       // triangles of image coordinates (s, t), six floats each
    uint32_t cover_count;     // none: the whole picture
    bool decal;               // on a face itself
} TcImage;

TcCore *tc_new(void);
void tc_free(TcCore *core);
char *tc_open(TcCore *core, const char *path);
char *tc_save(TcCore *core, const char *path);
// SwiftUI snapshot files may live outside the document's folder. location is nullable.
char *tc_open_at(TcCore *core, const char *snapshot, const char *location);
char *tc_save_at(TcCore *core, const char *snapshot, const char *location);
char *tc_execute(TcCore *core, const char *command, const char *params_json);
uint64_t tc_revision(const TcCore *core);
char *tc_timeline(TcCore *core);
char *tc_bodies(TcCore *core);
char *tc_looks(TcCore *core);
char *tc_set_look(TcCore *core, const char *change);
char *tc_sim_faces(TcCore *core, const char *body);
char *tc_simulate(TcCore *core, const char *study);
char *tc_set_sim_field(TcCore *core, const char *field);
char *tc_shown_sketches(TcCore *core);
char *tc_sketch(TcCore *core);
char *tc_profiles(TcCore *core, const char *sketch);
// An engineering drawing to `out`: PDF, SVG or DXF by its extension.
char *tc_drawing(TcCore *core, const char *out);
char *tc_drawing_with(TcCore *core, const char *out, const char *options);
// Renders what a camera sees (eye, target, up: three doubles each; fov radians) with Trigon's
// path tracer to the PNG `out`. Blocks until done: call it off the main thread.
char *tc_render(TcCore *core, const char *out, uint32_t width, uint32_t height, uint32_t samples,
                const double *eye, const double *target, const double *up, double fov);
// Progressive path tracing in the viewport: snapshots the scene and returns an opaque session
// that steps off the main thread without blocking TcCore. Free with tc_live_trace_free.
TcLiveTrace *tc_live_trace_start(TcCore *core, uint32_t width, uint32_t height,
                                 const double *eye, const double *target, const double *up, double fov);
uint32_t tc_live_trace_step(TcLiveTrace *trace, uint32_t samples, bool denoise, uint8_t *rgba_out, uint32_t rgba_len);
void tc_live_trace_free(TcLiveTrace *trace);

TcScene *tc_scene(const TcCore *core);
uint32_t tc_scene_body_count(const TcScene *scene);
uint64_t tc_scene_revision(const TcScene *scene);
bool tc_scene_bounds(const TcScene *scene, float *min, float *max);
bool tc_scene_body(const TcScene *scene, uint32_t index, TcBody *body);
uint32_t tc_scene_image_count(const TcScene *scene);
bool tc_scene_image(const TcScene *scene, uint32_t index, TcImage *image);
void tc_scene_free(TcScene *scene);

void tc_string_free(char *s);

// Lighting environment `name` (a preset: studio, softbox, sunset, overcast, dark) for the
// viewport's studio, or with `irradiance` its diffuse light: its size, then its texels into
// `out` (width * height * 4 floats, linear RGBA from the sky row down). False for an unknown
// name or a wrong count.
bool tc_environment_size(const char *name, bool irradiance, uint32_t *width, uint32_t *height);
bool tc_environment_pixels(const char *name, bool irradiance, float *out, uint32_t count);
// Lighting environment `name`'s dominant upper-hemisphere light: unit direction (three floats,
// environment +Z-up frame), concentration in [0, 1] and angular spread in radians.
bool tc_environment_key_light(const char *name, float *direction, float *concentration, float *spread);

// Renders a built-in library material swatch in Trigon's studio path tracer as `size × size`
// straight-alpha sRGB8 RGBA into `rgba_out` (`rgba_len == size * size * 4`). Call off the main
// thread; returns false on unknown material, wrong length, or unavailable GPU.
bool tc_render_swatch(const char *material_id, uint32_t size, uint32_t samples, uint8_t *rgba_out, uint32_t rgba_len);
