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
    uint selectedKind;    // 0 none, 1 face, 2 edge
    uint selectedBody;
    uint selectedIndex;
    uint hoverKind;
    uint hoverBody;
    uint hoverIndex;
    float3 color;
};

// Pick ids: kind in the top two bits, body in the next ten, index in the last twenty.
constant uint KIND_FACE = 1u << 30;
constant uint KIND_EDGE = 2u << 30;
inline uint pickID(uint kind, uint body, uint index) { return kind | ((body & 0x3FFu) << 20) | (index & 0xFFFFFu); }

struct VIn {
    float3 position [[attribute(0)]];
    float3 normal [[attribute(1)]];
};

struct VOut {
    float4 position [[position]];
    float3 world;
    float3 normal;
    float viewDepth;
};

vertex VOut mesh_vertex(VIn in [[stage_in]], constant Uniforms &u [[buffer(1)]]) {
    VOut o;
    o.position = u.viewProj * float4(in.position, 1);
    o.world = in.position;
    o.normal = in.normal;
    o.viewDepth = -(u.view * float4(in.position, 1)).z;
    return o;
}

// A studio look in grey: a soft sky over a darker ground, a key light from over the viewer's
// shoulder, and a rim at grazing angles that keeps silhouettes legible on a dark background.
fragment float4 mesh_fragment(VOut in [[stage_in]], uint prim [[primitive_id]], bool front [[front_facing]],
                              constant Uniforms &u [[buffer(1)]], device const uint *triFace [[buffer(2)]]) {
    float3 n = normalize(front ? in.normal : -in.normal);
    float3 v = normalize(u.eye - in.world);
    float3 sky = float3(0.92, 0.94, 0.98), ground = float3(0.30, 0.31, 0.33);
    float3 ambient = mix(ground, sky, n.z * 0.5 + 0.5) * 0.55;
    float3 key = normalize(v + float3(-0.35, 0.25, 0.65));
    float diffuse = max(dot(n, key), 0.0);
    float3 h = normalize(key + v);
    float spec = pow(max(dot(n, h), 0.0), 48.0) * 0.35;
    float rim = pow(1.0 - max(dot(n, v), 0.0), 3.0) * 0.25;
    float3 c = u.color * (ambient + diffuse * 0.62) + spec + rim;
    uint face = triFace[prim];
    if (u.selectedKind == 1 && u.selectedBody == u.body && u.selectedIndex == face) {
        c = mix(c, float3(0.20, 0.55, 1.00), 0.55);
    } else if (u.hoverKind == 1 && u.hoverBody == u.body && u.hoverIndex == face) {
        c = mix(c, float3(0.20, 0.55, 1.00), 0.22);
    }
    return float4(c, 1);
}

// Edges: one instance per segment, a quad widened across the segment on screen.
struct EOut {
    float4 position [[position]];
    uint edge [[flat]];
};

inline EOut edge_quad(uint vid, uint seg, constant Uniforms &u, device const float *points, device const uint *ids) {
    float3 a = float3(points[seg * 6 + 0], points[seg * 6 + 1], points[seg * 6 + 2]);
    float3 b = float3(points[seg * 6 + 3], points[seg * 6 + 4], points[seg * 6 + 5]);
    float4 pa = u.viewProj * float4(a, 1), pb = u.viewProj * float4(b, 1);
    float2 sa = pa.xy / pa.w * u.viewport * 0.5, sb = pb.xy / pb.w * u.viewport * 0.5;
    float2 dir = sb - sa;
    float len = length(dir);
    dir = len > 1e-5 ? dir / len : float2(1, 0);
    float2 side = float2(-dir.y, dir.x) * (u.edgeWidth * 0.5);
    bool atB = (vid & 1u) != 0;
    float s = (vid & 2u) != 0 ? 1.0 : -1.0;
    float4 p = atB ? pb : pa;
    float2 offset = (side * s + (atB ? dir : -dir) * u.edgeWidth * 0.5) / (u.viewport * 0.5) * p.w;
    EOut o;
    o.position = float4(p.xy + offset, p.z, p.w);
    // Lift toward the eye (reverse Z: larger is nearer) so an edge wins over its own faces.
    o.position.z += 2e-5 * p.w;
    o.edge = ids[seg];
    return o;
}

vertex EOut edge_vertex(uint vid [[vertex_id]], uint seg [[instance_id]], constant Uniforms &u [[buffer(1)]],
                        device const float *points [[buffer(0)]], device const uint *ids [[buffer(2)]]) {
    return edge_quad(vid, seg, u, points, ids);
}

fragment float4 edge_fragment(EOut in [[stage_in]], constant Uniforms &u [[buffer(1)]]) {
    if (u.selectedKind == 2 && u.selectedBody == u.body && u.selectedIndex == in.edge) return float4(0.25, 0.62, 1.0, 1);
    if (u.hoverKind == 2 && u.hoverBody == u.body && u.hoverIndex == in.edge) return float4(0.45, 0.72, 1.0, 1);
    return float4(0.07, 0.08, 0.09, 1);
}

// The pick pass: ids and view depth (mm in front of the eye) instead of colour.
struct PickOut {
    uint id [[color(0)]];
    float depth [[color(1)]];
};

fragment PickOut mesh_pick(VOut in [[stage_in]], uint prim [[primitive_id]], constant Uniforms &u [[buffer(1)]],
                           device const uint *triFace [[buffer(2)]]) {
    PickOut o;
    o.id = pickID(KIND_FACE, u.body, triFace[prim]);
    o.depth = in.viewDepth;
    return o;
}

struct EPickOut {
    float4 position [[position]];
    uint edge [[flat]];
    float viewDepth;
};

vertex EPickOut edge_pick_vertex(uint vid [[vertex_id]], uint seg [[instance_id]], constant Uniforms &u [[buffer(1)]],
                                 device const float *points [[buffer(0)]], device const uint *ids [[buffer(2)]]) {
    EOut e = edge_quad(vid, seg, u, points, ids);
    float3 a = float3(points[seg * 6 + 0], points[seg * 6 + 1], points[seg * 6 + 2]);
    EPickOut o;
    o.position = e.position;
    o.edge = e.edge;
    o.viewDepth = -(u.view * float4(a, 1)).z;
    return o;
}

fragment PickOut edge_pick(EPickOut in [[stage_in]], constant Uniforms &u [[buffer(1)]]) {
    PickOut o;
    o.id = pickID(KIND_EDGE, u.body, in.edge);
    o.depth = in.viewDepth;
    return o;
}
