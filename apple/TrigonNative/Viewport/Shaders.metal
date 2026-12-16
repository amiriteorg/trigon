#include <metal_stdlib>
using namespace metal;

// Shared with Renderer.swift (Uniforms, same order and alignment).
struct Uniforms {
    float4x4 viewProj;
    float4x4 view;
    float3 eye;
    float2 viewport;      // drawable pixels
    float edgeWidth;      // pixels
    uint body;            // the body being drawn
    uint selectedCount;   // pick ids in the selection buffer (buffer 3)
    uint hasValues;       // a result per vertex in buffer 4, drawn as a colour map
    uint sectioned;       // 1: cut by the section plane `clip`
    uint hoverKind;
    uint hoverBody;
    uint hoverIndex;
    float3 color;
    float metallic;
    float roughness;
    float4 clip;          // section plane: normal xyz, offset w; the side dot(p, n) > w is cut away
    uint analysis;        // 0 none, 1 zebra, 2 draft
    float stripes;        // zebra: stripes across the reflected sky
    float4 pull;          // draft: pull direction xyz, sine of the draft angle w
    uint studio;          // 1: the Render workspace's studio, lit by the environment (texture 0)
    float envIntensity;   // the environment's strength
    float exposure;       // 2 to the exposure in stops
    float envLevels;      // the environment map's mip levels
    float2 envRot;        // cos and sin of minus the environment's turn about Z
};

// ---- the studio: the path tracer's environment, live ----

constexpr sampler envSampler(filter::linear, mip_filter::linear, s_address::repeat, t_address::clamp_to_edge);

// Where world direction `d` reads the equirectangular map, as the path tracer's `pixel_of`
// after its turn Rz(-rotation): u from +X towards +Y, v down from +Z.
inline float2 envUV(float3 d, float2 rot) {
    float3 e = normalize(float3(rot.x * d.x - rot.y * d.y, rot.y * d.x + rot.x * d.y, d.z));
    float u = atan2(e.y, e.x) / (2.0 * M_PI_F);
    return float2(u < 0.0 ? u + 1.0 : u, acos(clamp(e.z, -1.0, 1.0)) / M_PI_F);
}

// The path tracer's tone curve (Narkowicz 2016, ACES filmic), then sRGB for the screen.
inline float3 acesDisplay(float3 x) {
    float3 v = clamp(x, 0.0, 1e4);
    float3 m = saturate((v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14));
    return select(1.055 * pow(m, 1.0 / 2.4) - 0.055, m * 12.92, m <= 0.0031308);
}

// A material lit by the environment: diffuse from its irradiance (texture 1),
// the reflection from the map as sharp as the surface is smooth, metals tinted, Fresnel at
// grazing angles. Linear in, display out.
inline float3 studioShade(constant Uniforms &u, texture2d<float> env, texture2d<float> irradianceMap, float3 albedo,
                          float metallic, float roughness, float3 n, float3 world) {
    float3 v = normalize(u.eye - world);
    float rough = clamp(roughness, 0.04, 1.0);
    float top = max(u.envLevels - 1.0, 0.0);
    float3 irradiance = irradianceMap.sample(envSampler, envUV(n, u.envRot), level(0)).rgb;
    // A rough surface reflects a wide cone: the blur grows as the square root of roughness,
    // so a bead-blasted metal catches the soft boxes around its mirror direction as the path
    // tracer's integral does, not only the dark room straight along it.
    float3 reflected = env.sample(envSampler, envUV(reflect(-v, n), u.envRot), level(sqrt(rough) * (top - 1.0))).rgb;
    float nv = saturate(dot(n, v));
    float3 f0 = mix(float3(0.04), albedo, metallic);
    float3 fresnel = f0 + (max(float3(1.0 - rough), f0) - f0) * pow(1.0 - nv, 5.0);
    float3 diffuse = (1.0 - fresnel) * (1.0 - metallic) * albedo * irradiance;
    return acesDisplay((diffuse + fresnel * reflected) * u.envIntensity * u.exposure);
}

inline bool cutAway(constant Uniforms &u, float3 p) { return u.sectioned != 0 && dot(p, u.clip.xyz) > u.clip.w; }

// Pick ids: kind in the top two bits, body in the next ten, index in the last twenty.
constant uint KIND_FACE = 1u << 30;
constant uint KIND_EDGE = 2u << 30;
inline uint pickID(uint kind, uint body, uint index) { return kind | ((body & 0x3FFu) << 20) | (index & 0xFFFFFu); }

inline bool isSelected(constant Uniforms &u, device const uint *selected, uint id) {
    for (uint i = 0; i < min(u.selectedCount, 256u); i++) { if (selected[i] == id) return true; }
    return false;
}

// A whole body picked (kind 0, every index bit set), or hovered under the Body filter (kind 4).
inline bool bodySelected(constant Uniforms &u, device const uint *selected) {
    return isSelected(u, selected, pickID(0u, u.body, 0xFFFFFu));
}
inline bool bodyHovered(constant Uniforms &u) { return u.hoverKind == 4 && u.hoverBody == u.body; }

struct VIn {
    float3 position [[attribute(0)]];
    float3 normal [[attribute(1)]];
};

struct VOut {
    float4 position [[position]];
    float3 world;
    float3 normal;
    float viewDepth;
    float value;
};

// `swing`: how far along a natural mode's movement (`motion`, x, y, z per vertex) the body is
// now; 0 when it does not swing.
vertex VOut mesh_vertex(VIn in [[stage_in]], uint vid [[vertex_id]], constant Uniforms &u [[buffer(1)]],
                        device const float *values [[buffer(4)]], device const float *motion [[buffer(5)]],
                        constant float &swing [[buffer(6)]]) {
    VOut o;
    o.value = u.hasValues != 0 ? values[vid] : 0.0;
    float3 p = in.position;
    if (swing != 0.0) p += float3(motion[3 * vid], motion[3 * vid + 1], motion[3 * vid + 2]) * swing;
    o.position = u.viewProj * float4(p, 1);
    o.world = p;
    o.normal = in.normal;
    o.viewDepth = -(u.view * float4(p, 1)).z;
    return o;
}

// A studio look lit from the camera, as product renders are: a soft key light from the upper
// left, a dimmer fill from the right, sky above and ground below on screen, a tight highlight
// and a rim at grazing angles that keeps silhouettes legible on the dark background. Lit from
// the viewer, the design looks the same however it is turned.
fragment float4 mesh_fragment(VOut in [[stage_in]], uint prim [[primitive_id]], bool front [[front_facing]],
                              constant Uniforms &u [[buffer(1)]], device const uint *triFace [[buffer(2)]],
                              device const uint *selected [[buffer(3)]], texture2d<float> env [[texture(0)]],
                              texture2d<float> irradianceMap [[texture(1)]]) {
    if (cutAway(u, in.world)) discard_fragment();
    if (u.sectioned != 0 && !front) {
        // Inside the body, seen through the cut: the section, flat and hatched as a drawing shows it.
        float hatch = fmod(in.position.x + in.position.y, 9.0) < 1.6 ? 0.62 : 0.78;
        return float4(float3(hatch), 1);
    }
    float3 base = pow(max(u.color, float3(0)), float3(1.0 / 2.2)); // linear material → display
    float3 nw = normalize(front ? in.normal : -in.normal);
    float3 n = normalize((u.view * float4(nw, 0)).xyz);
    float3 v = float3(0, 0, 1);
    float3 key = normalize(float3(-0.45, 0.60, 0.66));
    float3 fill = normalize(float3(0.70, 0.05, 0.45));
    float wrapKey = saturate((dot(n, key) + 0.15) / 1.15);
    // Balanced so a face square to the key is light grey, not white: tops read lightest, the
    // sides in two steps darker, as SolidCraft shows a part.
    float diffuse = wrapKey * 0.62 + saturate(dot(n, fill)) * 0.24;
    float hemi = mix(0.10, 0.26, n.y * 0.5 + 0.5);
    float3 h = normalize(key + v);
    // Rougher, broader highlight; a metal's is its own colour, and it mirrors a studio (a
    // bright sky above, a dark floor below, a soft horizon) instead of scattering light.
    float power = mix(220.0, 10.0, u.roughness);
    float3 specColor = mix(float3(0.30), base * 1.4, u.metallic);
    float3 spec = pow(saturate(dot(n, h)), power) * specColor * mix(1.0, 0.35, u.roughness);
    float3 r = reflect(-v, n);
    // A studio's floor is a soft grey, not black, so a metal's sides still read as metal.
    float3 studio = mix(float3(0.26), float3(0.95), smoothstep(-0.35, 0.55, r.y)) + exp(-abs(r.y) * 14.0) * 0.30;
    float3 mirror = studio * base * u.metallic * (1.0 - u.roughness * 0.7);
    float rim = pow(1.0 - saturate(n.z), 4.0) * 0.16;
    float3 c = base * (hemi + diffuse) * (1.0 - u.metallic * 0.85) + mirror + spec + rim;
    if (u.hasValues != 0) {
        // A study's result as engineering tools show it: blue (none) through green and yellow
        // to red (the largest), lit softly so the shape still reads.
        float t = saturate(in.value);
        float3 stops[5] = { float3(0.10, 0.25, 0.90), float3(0.05, 0.75, 0.95), float3(0.20, 0.85, 0.30),
                            float3(0.98, 0.85, 0.15), float3(0.90, 0.15, 0.10) };
        float x = t * 4.0;
        uint k = min(uint(x), 3u);
        float3 map = mix(stops[k], stops[k + 1], x - float(k));
        c = map * (0.55 + 0.45 * saturate(diffuse + 0.2)) + spec * 0.3;
    }
    if (u.analysis == 1) {
        // Zebra: a mirror of a room striped by height. A smooth join carries the stripes on;
        // a kink breaks them.
        float3 rw = reflect(-normalize(u.eye - in.world), nw);
        float band = fract(u.stripes * (asin(clamp(rw.z, -1.0, 1.0)) / M_PI_F + 0.5));
        c = band < 0.5 ? float3(0.07) : float3(0.95);
    } else if (u.analysis == 2) {
        // Draft: faces that release along the pull green, against it red, steeper than the
        // draft angle either way yellow.
        float d = dot(nw, u.pull.xyz);
        float3 tint = d >= u.pull.w ? float3(0.25, 0.75, 0.35) : d <= -u.pull.w ? float3(0.85, 0.25, 0.20) : float3(0.95, 0.80, 0.20);
        c = tint * (0.55 + 0.45 * saturate(diffuse + 0.2));
    }
    if (u.studio != 0 && u.hasValues == 0 && u.analysis == 0) {
        c = studioShade(u, env, irradianceMap, max(u.color, float3(0)), u.metallic, u.roughness, nw, in.world);
    }
    uint face = triFace[prim];
    if (isSelected(u, selected, pickID(KIND_FACE, u.body, face))) {
        c = mix(c, float3(0.92, 0.94, 0.97), 0.42);
    } else if (bodySelected(u, selected)) {
        // A whole body: lit a little less than a face, so a face picked on it still stands out.
        c = mix(c, float3(0.92, 0.94, 0.97), 0.30);
    } else if (bodyHovered(u) || (u.hoverKind == 1 && u.hoverBody == u.body && u.hoverIndex == face)) {
        c = mix(c, float3(0.92, 0.94, 0.97), 0.16);
    }
    return float4(c, 1);
}

// Edges: one instance per segment, a quad widened across the segment on screen.
struct EOut {
    float4 position [[position]];
    uint edge [[flat]];
    float3 world;
};

inline EOut edge_quad(uint vid, uint seg, constant Uniforms &u, device const float *points, device const uint *ids, float width) {
    float3 a = float3(points[seg * 6 + 0], points[seg * 6 + 1], points[seg * 6 + 2]);
    float3 b = float3(points[seg * 6 + 3], points[seg * 6 + 4], points[seg * 6 + 5]);
    float4 pa = u.viewProj * float4(a, 1), pb = u.viewProj * float4(b, 1);
    float2 sa = pa.xy / pa.w * u.viewport * 0.5, sb = pb.xy / pb.w * u.viewport * 0.5;
    float2 dir = sb - sa;
    float len = length(dir);
    dir = len > 1e-5 ? dir / len : float2(1, 0);
    float2 side = float2(-dir.y, dir.x) * (width * 0.5);
    bool atB = (vid & 1u) != 0;
    float s = (vid & 2u) != 0 ? 1.0 : -1.0;
    float4 p = atB ? pb : pa;
    float2 offset = (side * s + (atB ? dir : -dir) * width * 0.5) / (u.viewport * 0.5) * p.w;
    EOut o;
    o.position = float4(p.xy + offset, p.z, p.w);
    // Lift toward the eye (reverse Z: larger is nearer) so an edge wins over its own faces: by
    // a fraction of its depth, so hidden edges just behind a corner stay hidden.
    o.position.z *= 1.0008;
    o.edge = ids[seg];
    o.world = atB ? b : a;
    return o;
}

vertex EOut edge_vertex(uint vid [[vertex_id]], uint seg [[instance_id]], constant Uniforms &u [[buffer(1)]],
                        device const float *points [[buffer(0)]], device const uint *ids [[buffer(2)]],
                        device const uint *selected [[buffer(3)]]) {
    // A picked edge is drawn thick enough to see at a glance; a hovered one a little wider.
    uint id = pickID(KIND_EDGE, u.body, ids[seg]);
    float width = u.edgeWidth;
    if (isSelected(u, selected, id)) width *= 2.6;
    else if (bodySelected(u, selected)) width *= 1.5;
    else if (u.hoverKind == 2 && u.hoverBody == u.body && u.hoverIndex == ids[seg]) width *= 1.8;
    return edge_quad(vid, seg, u, points, ids, width);
}

fragment float4 edge_fragment(EOut in [[stage_in]], constant Uniforms &u [[buffer(1)]], device const uint *selected [[buffer(3)]]) {
    if (cutAway(u, in.world)) discard_fragment();
    if (isSelected(u, selected, pickID(KIND_EDGE, u.body, in.edge)) || bodySelected(u, selected)) return float4(0.97, 0.98, 1.0, 1);
    if (u.hoverKind == 2 && u.hoverBody == u.body && u.hoverIndex == in.edge) return float4(0.80, 0.82, 0.86, 1);
    return float4(0.07, 0.08, 0.09, 1);
}

// The pick pass: ids and view depth (mm in front of the eye) instead of colour.
struct PickOut {
    uint id [[color(0)]];
    float depth [[color(1)]];
};

fragment PickOut mesh_pick(VOut in [[stage_in]], uint prim [[primitive_id]], constant Uniforms &u [[buffer(1)]],
                           device const uint *triFace [[buffer(2)]]) {
    if (cutAway(u, in.world)) discard_fragment();
    PickOut o;
    o.id = pickID(KIND_FACE, u.body, triFace[prim]);
    o.depth = in.viewDepth;
    return o;
}

struct EPickOut {
    float4 position [[position]];
    uint edge [[flat]];
    float viewDepth;
    float3 world;
};

vertex EPickOut edge_pick_vertex(uint vid [[vertex_id]], uint seg [[instance_id]], constant Uniforms &u [[buffer(1)]],
                                 device const float *points [[buffer(0)]], device const uint *ids [[buffer(2)]]) {
    EOut e = edge_quad(vid, seg, u, points, ids, u.edgeWidth);
    float3 a = float3(points[seg * 6 + 0], points[seg * 6 + 1], points[seg * 6 + 2]);
    EPickOut o;
    o.position = e.position;
    o.edge = e.edge;
    o.viewDepth = -(u.view * float4(a, 1)).z;
    o.world = e.world;
    return o;
}

fragment PickOut edge_pick(EPickOut in [[stage_in]], constant Uniforms &u [[buffer(1)]]) {
    if (cutAway(u, in.world)) discard_fragment();
    PickOut o;
    o.id = pickID(KIND_EDGE, u.body, in.edge);
    o.depth = in.viewDepth;
    return o;
}

// Overlay lines (the sketch, the rubber band): segments widened on screen, one colour, drawn
// over the model so a sketch on a face is never hidden in it.
struct LineUniforms {
    float4x4 viewProj;
    float2 viewport;
    float width;
    float4 color;
};

struct LOut { float4 position [[position]]; };

vertex LOut line_vertex(uint vid [[vertex_id]], uint seg [[instance_id]], constant LineUniforms &u [[buffer(1)]],
                        device const float *points [[buffer(0)]]) {
    float3 a = float3(points[seg * 6 + 0], points[seg * 6 + 1], points[seg * 6 + 2]);
    float3 b = float3(points[seg * 6 + 3], points[seg * 6 + 4], points[seg * 6 + 5]);
    float4 pa = u.viewProj * float4(a, 1), pb = u.viewProj * float4(b, 1);
    float2 sa = pa.xy / pa.w * u.viewport * 0.5, sb = pb.xy / pb.w * u.viewport * 0.5;
    float2 dir = sb - sa;
    float len = length(dir);
    dir = len > 1e-5 ? dir / len : float2(1, 0);
    float2 side = float2(-dir.y, dir.x) * (u.width * 0.5);
    bool atB = (vid & 1u) != 0;
    float s = (vid & 2u) != 0 ? 1.0 : -1.0;
    float4 p = atB ? pb : pa;
    float2 offset = (side * s + (atB ? dir : -dir) * u.width * 0.5) / (u.viewport * 0.5) * p.w;
    LOut o;
    // A line on a face (a sketch on it) is lifted a fraction of its depth to win over the face.
    o.position = float4(p.xy + offset, p.z * 1.0008, p.w);
    return o;
}

fragment float4 line_fragment(LOut in [[stage_in]], constant LineUniforms &u [[buffer(1)]]) { return u.color; }

// Canvases and decals: textured triangles (x, y, z, u, v per corner) at their faces' depth,
// drawn a hair nearer so a decal shows on its face, blended by the picture's alpha and opacity.
struct PictureUniforms {
    float4x4 viewProj;
    float4 clip;
    float opacity;
    uint sectioned;
};

struct POut {
    float4 position [[position]];
    float3 world;
    float2 uv;
};

vertex POut picture_vertex(uint vid [[vertex_id]], device const float *v [[buffer(0)]], constant PictureUniforms &u [[buffer(1)]]) {
    POut o;
    device const float *p = v + vid * 5;
    o.world = float3(p[0], p[1], p[2]);
    o.uv = float2(p[3], p[4]);
    o.position = u.viewProj * float4(o.world, 1);
    // Reverse Z: a larger depth is nearer. 0.05% of the distance nearer beats the face it is on.
    o.position.z *= 1.0005;
    return o;
}

fragment float4 picture_fragment(POut in [[stage_in]], constant PictureUniforms &u [[buffer(1)]],
                                 texture2d<float> picture [[texture(0)]]) {
    if (u.sectioned != 0 && dot(in.world, u.clip.xyz) > u.clip.w) discard_fragment();
    constexpr sampler s(filter::linear, mip_filter::linear, address::clamp_to_edge);
    float4 c = picture.sample(s, in.uv);
    c.a *= u.opacity;
    if (c.a < 0.004) discard_fragment();
    return c;
}

// ---- the studio's backdrop and ground ----

struct BackdropUniforms {
    float4x4 inverseViewProj;
    float3 eye;
    uint kind;            // 0 the environment, 1 a colour, 2 a checker (transparent)
    float3 color;         // linear, for a colour
    float envIntensity;
    float2 envRot;
    float exposure;
    float envLevels;
};

struct BackdropOut { float4 position [[position]]; float2 ndc; };

// One triangle over the whole screen, at the far plane (reverse Z: depth 0).
vertex BackdropOut backdrop_vertex(uint vid [[vertex_id]]) {
    float2 p = float2(float((vid << 1) & 2), float(vid & 2)) * 2.0 - 1.0;
    BackdropOut o;
    o.position = float4(p, 0.0, 1.0);
    o.ndc = p;
    return o;
}

fragment float4 backdrop_fragment(BackdropOut in [[stage_in]], constant BackdropUniforms &b [[buffer(0)]],
                                  texture2d<float> env [[texture(0)]]) {
    if (b.kind == 1) return float4(pow(max(b.color, float3(0)), float3(1.0 / 2.2)), 1);
    if (b.kind == 2) {
        bool odd = (int(floor(in.position.x / 24.0)) + int(floor(in.position.y / 24.0))) & 1;
        return float4(float3(odd ? 0.36 : 0.30), 1);
    }
    float4 nearP = b.inverseViewProj * float4(in.ndc, 1.0, 1.0);
    float4 farP = b.inverseViewProj * float4(in.ndc, 0.1, 1.0);
    float3 d = normalize(farP.xyz / farP.w - nearP.xyz / nearP.w);
    // A touch soft, as a lens focused on the model sees what is far behind it.
    float3 c = env.sample(envSampler, envUV(d, b.envRot), level(1.0)).rgb;
    return float4(acesDisplay(c * b.envIntensity * b.exposure), 1);
}

struct ShadowUniforms {
    float4x4 lightViewProj;
    float4 clip;
    uint sectioned;
    uint pad0;
    uint pad1;
    uint pad2;
};

struct ShadowOut {
    float4 position [[position]];
    float3 world;
};

vertex ShadowOut shadow_vertex(VIn in [[stage_in]], uint vid [[vertex_id]],
                               constant ShadowUniforms &s [[buffer(1)]],
                               device const float *motion [[buffer(5)]],
                               constant float &swing [[buffer(6)]]) {
    float3 p = in.position;
    if (swing != 0.0) p += float3(motion[3 * vid], motion[3 * vid + 1], motion[3 * vid + 2]) * swing;
    ShadowOut o;
    o.position = s.lightViewProj * float4(p, 1);
    o.world = p;
    return o;
}

fragment void shadow_fragment(ShadowOut in [[stage_in]], constant ShadowUniforms &s [[buffer(1)]]) {
    if (s.sectioned != 0 && dot(in.world, s.clip.xyz) > s.clip.w) discard_fragment();
}

// Sixteen points on the unit disk (Vogel spiral), rotated per pixel so soft penumbrae read smoothly.
constant float2 kShadowDisk[16] = {
    float2( 0.1767,  0.0000), float2(-0.2255,  0.2055), float2( 0.0327, -0.3941), float2( 0.3052,  0.3490),
    float2(-0.5205, -0.0972), float2( 0.4832, -0.3358), float2(-0.1844,  0.6165), float2(-0.2647, -0.6305),
    float2( 0.6596,  0.3081), float2(-0.7524,  0.1753), float2( 0.5008, -0.6331), float2(-0.0298,  0.8442),
    float2(-0.5210, -0.7130), float2( 0.8693,  0.2923), float2(-0.8808,  0.3547), float2( 0.5621, -0.8087),
};

constexpr sampler shadowSampler(coord::normalized, filter::linear, address::clamp_to_edge, compare_func::greater);
constexpr sampler shadowDepthSampler(coord::normalized, filter::nearest, address::clamp_to_edge);

struct GroundUniforms {
    float4x4 viewProj;
    float4x4 lightViewProj;
    float4 centre;        // xy the model's middle, z the ground's height, w shadow depth bias
    float4 extent;        // xy half the model's footprint, z cast shadow strength, w contact shadow strength
    float4 quad;          // xy ground quad min XY, zw ground quad max XY
    float4 eye;           // xyz camera eye, w tan(spread) * mapDepth / mapWidth (PCSS penumbra scale)
};

struct GroundOut { float4 position [[position]]; float3 world; };

vertex GroundOut ground_vertex(uint vid [[vertex_id]], constant GroundUniforms &g [[buffer(0)]]) {
    float2 xy = float2((vid & 1) ? g.quad.z : g.quad.x, (vid & 2) ? g.quad.w : g.quad.y);
    float3 p = float3(xy, g.centre.z);
    GroundOut o;
    o.position = g.viewProj * float4(p, 1);
    o.world = p;
    return o;
}

// A shadow catcher: soft contact shadow under the model's footprint combined with the directional
// shadow cast from the environment's brightest light (distance-dependent PCSS soft penumbra).
fragment float4 ground_fragment(GroundOut in [[stage_in]], constant GroundUniforms &g [[buffer(0)]],
                                depth2d<float> shadowMap [[texture(0)]]) {
    if (g.eye.z < g.centre.z) discard_fragment();
    float2 q = (in.world.xy - g.centre.xy) / max(g.extent.xy, float2(1e-3));
    float contact = (1.0 - smoothstep(0.35, 1.45, length(q))) * g.extent.w;
    float castShadow = 0.0;
    float4 lclip = g.lightViewProj * float4(in.world, 1.0);
    float3 lndc = lclip.xyz / max(lclip.w, 1e-6);
    float2 uv = float2(lndc.x * 0.5 + 0.5, 0.5 - lndc.y * 0.5);
    if (uv.x > 0.002 && uv.x < 0.998 && uv.y > 0.002 && uv.y < 0.998 && lndc.z > 0.0 && lndc.z < 1.0) {
        float angle = fract(52.9829189 * fract(dot(in.position.xy, float2(0.06711056, 0.00583715)))) * (2.0 * M_PI_F);
        float c = cos(angle), s = sin(angle);
        float2x2 spin = float2x2(c, s, -s, c);
        float depth = lndc.z - g.centre.w;
        float searchR = clamp(g.eye.w * 0.30, 0.008, 0.065);
        float blockerSum = 0.0;
        float blockers = 0.0;
        for (int i = 0; i < 8; i++) {
            float2 tap = uv + (spin * kShadowDisk[i * 2]) * searchR;
            float d = shadowMap.sample(shadowDepthSampler, tap);
            if (d < depth) {
                blockerSum += d;
                blockers += 1.0;
            }
        }
        if (blockers > 0.0) {
            float height = max(lndc.z - blockerSum / blockers, 0.0);
            float penumbra = clamp(height * g.eye.w, 0.0025, 0.065);
            float sum = 0.0;
            for (int i = 0; i < 16; i++) {
                float2 tap = uv + (spin * kShadowDisk[i]) * penumbra;
                sum += shadowMap.sample_compare(shadowSampler, tap, depth);
            }
            float atten = 1.0 / (1.0 + height * 0.85);
            castShadow = (sum / 16.0) * g.extent.z * atten;
        }
    }
    float shadow = 1.0 - (1.0 - contact) * (1.0 - castShadow);
    if (shadow < 0.002) discard_fragment();
    return float4(0, 0, 0, shadow);
}
