@group(0) @binding(0) var<uniform> in_reso: vec2<f32>;
@group(0) @binding(1) var<uniform> in_time: f32;

struct VertexInput {
    @location(0) position: vec2<f32>,
}

struct VertexOutput {
    @builtin(position) gl_Position: vec4<f32>,
}

@vertex 
fn main(in_vert: VertexInput) -> VertexOutput {
    return VertexOutput(vec4<f32>(in_vert.position.x, in_vert.position.y, 0f, 1f));
}

// Used for generating types, not actually used (replaced by user shader with same signature)
@fragment
fn frag_main() -> @location(0) vec4f {
    return vec4f(1., 0., 0., 1.);
}