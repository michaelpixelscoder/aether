#import bevy_pbr::{
    mesh_functions,
    mesh_view_bindings::{view, globals},
    forward_io::{Vertex, VertexOutput},
    view_transformations::position_world_to_clip,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(100) var<uniform> plate: vec4<f32>;

@vertex
fn vertex(v: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let model = mesh_functions::get_world_from_local(v.instance_index);
    let p = v.position;
    let t = globals.time + plate.z;
    let seed = v.color.x;
    let depth = v.color.z;
    // Keep in sync with Tile::pose for the adjoining curtain lip.
    let a = 1.74*p.z + 0.93*p.x - 2.6*t;
    let b = 3.1*p.x - 2.2*p.z + 1.9*t;
    let c = seed*31.0 + t*(3.3 + 1.6*seed);
    let h = 0.042*sin(a) + 0.019*sin(b) + 0.009*sin(c);
    let n = normalize(vec3<f32>(
        -v.normal.x - 0.039*cos(a) - 0.059*cos(b) + 0.045*cos(c),
        1.0, -v.normal.y - 0.073*cos(a) + 0.042*cos(b) + 0.036*sin(c)));
    let center = p + vec3<f32>(0.0,h,0.0);
    let corner = vec3<f32>((v.uv.x-0.5)*plate.x,-v.normal.z*plate.y,(0.5-v.uv.y)*plate.x);
    // Shortest rotation from +Y to the tile normal, identical for all corners.
    let axis = vec3<f32>(n.z,0.0,-n.x);
    let q = center + corner + cross(axis,corner) + cross(axis,cross(axis,corner))/(1.0+n.y);
    out.world_position = model * vec4<f32>(q,1.0);
    out.position = position_world_to_clip(out.world_position.xyz);
    out.world_normal = normalize((model * vec4<f32>(n,0.0)).xyz);
    out.uv = v.uv;
    let wave = 0.7*sin(a) + 0.3*sin(b);
    let eye = normalize(view.world_position - (model * vec4<f32>(center,1.0)).xyz);
    let half_dir = normalize(eye + (model * vec4<f32>(-0.35,0.86,-0.36,0.0)).xyz);
    let shine = pow(max(dot(out.world_normal,half_dir),0.0),180.0);
    let glint = max(wave*0.8 + seed*0.64 - 1.07,0.0)*4.0 + shine;
    let foam = v.color.y * max(seed + wave*0.2 - 0.36,0.0)*3.0;
    let light = 0.77 + 0.38*wave + seed*0.34;
    let visible = clamp((t-v.color.w+0.12)/0.12,0.0,1.0);
    out.color = select(vec4<f32>(light+23.0*glint+26.0*foam,
        light/(1.0+depth*0.24)+3.0*(glint+foam),light*0.85+glint+foam,
        (0.94+0.015*depth)*visible),vec4<f32>(0.32,0.54,0.78,0.34*visible),v.normal.z>0.5);
#ifdef VERTEX_OUTPUT_INSTANCE_INDEX
    out.instance_index = v.instance_index;
#endif
    return out;
}
