// MiniceOS patch: resolves a multisampled texture where the viewport is (the region with meshes), averaging its
// samples like a hardware resolve; the texture's pixels are the target's pixels.
var<private> corners: array<vec2<f32>, 6> = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0),
    vec2<f32>(1.0, 0.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(0.0, 0.0),
    vec2<f32>(0.0, 1.0),
    vec2<f32>(1.0, 1.0)
);

@group(0) @binding(0) var u_texture: texture_multisampled_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let c = corners[vertex_index];
    return vec4<f32>(c * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(floor(position.xy));
    let n = textureNumSamples(u_texture);
    var sum = vec4<f32>(0.0);
    for (var i = 0u; i < n; i++) {
        sum += textureLoad(u_texture, p, i32(i));
    }
    return sum / f32(n);
}
