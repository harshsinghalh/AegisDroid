// AegisDroid Liquid Glass Optical Displacement & Chromatic Dispersion Shader
// Generates SDF normal map, Snell refraction displacement vectors, Fresnel rim,
// and RGB chromatic edge dispersion strictly inside the glass bezel band.

struct GlassUniforms {
  resolution: vec2<f32>,
  half_size: vec2<f32>,
  corner_radius: f32,
  refraction_height: f32,
  refraction_offset: f32,
  dispersion: f32,
  ior: f32,
  tint_alpha: f32,
  pointer_angle: f32,
  pointer_proximity: f32,
};

@group(0) @binding(0) var<uniform> u: GlassUniforms;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var src_sampler: sampler;
@group(0) @binding(3) var normal_out: texture_storage_2d<rgba16float, write>;

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
  let clamped_r = min(max(0.0, r), min(b.x, b.y));
  let q = abs(p) - b + vec2<f32>(clamped_r, clamped_r);
  return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - clamped_r;
}

fn sdf_normal(p: vec2<f32>, b: vec2<f32>, r: f32) -> vec2<f32> {
  let eps = 0.75;
  let dx = sd_rounded_box(p + vec2<f32>(eps, 0.0), b, r) - sd_rounded_box(p - vec2<f32>(eps, 0.0), b, r);
  let dy = sd_rounded_box(p + vec2<f32>(0.0, eps), b, r) - sd_rounded_box(p - vec2<f32>(0.0, eps), b, r);
  let grad = vec2<f32>(dx, dy);
  let len = max(length(grad), 1e-5);
  return grad / len;
}

fn schlick_fresnel(cos_theta: f32, ior: f32) -> f32 {
  let c = clamp(cos_theta, 0.0, 1.0);
  let f0_root = (1.0 - ior) / (1.0 + ior);
  let f0 = f0_root * f0_root;
  return f0 + (1.0 - f0) * pow(1.0 - c, 5.0);
}

// Compute pass: packs inward normal (xy), Fresnel rim factor (z), and SDF mask (w).
@compute @workgroup_size(8, 8)
fn build_normal_map(@builtin(global_invocation_id) gid: vec3<u32>) {
  let dims = vec2<u32>(u32(max(u.resolution.x, 1.0)), u32(max(u.resolution.y, 1.0)));
  if (gid.x >= dims.x || gid.y >= dims.y) {
    return;
  }

  let frag = vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5);
  let p = frag - u.resolution * 0.5;
  let d = sd_rounded_box(p, u.half_size, u.corner_radius);
  let n = sdf_normal(p, u.half_size, u.corner_radius);

  let depth = max(0.0, -d);
  let edge_t = clamp(1.0 - depth / max(u.refraction_height, 1.0), 0.0, 1.0);
  let slope = sin(edge_t * 1.5707963);
  let cos_i = clamp(1.0 - slope * 0.85, 0.0, 1.0);
  let fresnel = schlick_fresnel(cos_i, u.ior);

  let mask = smoothstep(1.0, -1.0, d);
  textureStore(normal_out, vec2<i32>(gid.xy), vec4<f32>(n * slope, fresnel, mask));
}

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> VsOut {
  var positions = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(3.0, -1.0),
    vec2<f32>(-1.0, 3.0)
  );
  let pos = positions[vid];
  var out: VsOut;
  out.pos = vec4<f32>(pos, 0.0, 1.0);
  out.uv = vec2<f32>(pos.x * 0.5 + 0.5, 0.5 - pos.y * 0.5);
  return out;
}

@fragment
fn fs_liquid_glass(in: VsOut) -> @location(0) vec4<f32> {
  let frag = in.uv * u.resolution;
  let p = frag - u.resolution * 0.5;
  let d = sd_rounded_box(p, u.half_size, u.corner_radius);
  if (d > 1.0) {
    discard;
  }

  let n = sdf_normal(p, u.half_size, u.corner_radius);
  let depth = max(0.0, -d);
  let edge_t = clamp(1.0 - depth / max(u.refraction_height, 1.0), 0.0, 1.0);
  let slope = sin(edge_t * 1.5707963);

  let disp_px = n * slope * u.refraction_offset * 0.25;
  let disp_uv = disp_px / max(u.resolution, vec2<f32>(1.0, 1.0));
  let chroma = u.dispersion * slope * 0.18;

  let r = textureSample(src_tex, src_sampler, clamp(in.uv + disp_uv * (1.0 + chroma), vec2<f32>(0.0), vec2<f32>(1.0))).r;
  let g = textureSample(src_tex, src_sampler, clamp(in.uv + disp_uv, vec2<f32>(0.0), vec2<f32>(1.0))).g;
  let b = textureSample(src_tex, src_sampler, clamp(in.uv + disp_uv * (1.0 - chroma), vec2<f32>(0.0), vec2<f32>(1.0))).b;

  let cos_i = clamp(1.0 - slope * 0.85, 0.0, 1.0);
  let fresnel = schlick_fresnel(cos_i, u.ior);

  // Specular glint aligned to pointer direction for metallic rim response.
  let angle = atan2(p.y, p.x);
  let aligned = cos(angle - u.pointer_angle);
  let rim_spec = pow(max(aligned, 0.0), 8.0) * u.pointer_proximity * edge_t;

  // Thin-film chromatic edge bands (#7BF0FF, #FFD29D, #C49BFF)
  let cyan_band = pow(max(cos(angle - (u.pointer_angle + 0.244)), 0.0), 14.0) * edge_t * u.pointer_proximity;
  let violet_band = pow(max(cos(angle - (u.pointer_angle - 0.244)), 0.0), 14.0) * edge_t * u.pointer_proximity;
  let caustic_band = pow(max(cos(angle - (u.pointer_angle + 3.1415926)), 0.0), 12.0) * edge_t * u.pointer_proximity;

  let irid =
    vec3<f32>(0.482, 0.941, 1.0) * cyan_band * 0.45 +
    vec3<f32>(0.769, 0.608, 1.0) * violet_band * 0.45 +
    vec3<f32>(1.0, 0.824, 0.616) * caustic_band * 0.32;

  let base = mix(vec3<f32>(r, g, b), vec3<f32>(0.098, 0.114, 0.149), u.tint_alpha);
  let final_rgb = base + vec3<f32>(0.91, 0.93, 0.96) * (fresnel * 0.18 + rim_spec * 0.48) + irid;
  let alpha = smoothstep(1.0, -0.75, d);

  return vec4<f32>(final_rgb, alpha);
}
