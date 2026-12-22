//! Same studio lighting, ground plane and packed alpha handling as the reference viewer.

pub(super) const BACKGROUND: &str = r#"
#version 330
out vec2 uv;
void main(){
    uv = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
    gl_Position = vec4(uv, 0., 1.);
}
"#;

pub(super) const BACKDROP: &str = r#"
#version 330
in vec2 uv;
out vec4 outColor;
uniform vec3 rightAxis, upAxis, eye, extents;
uniform vec2 frame, shift;
void main(){
    vec3 base = vec3(.085, .105, .137) + .068 * exp(-dot(uv,uv)*1.1) + .015*uv.y;
    if (eye.z > .02) {
        vec2 v = (uv-shift)*frame;
        vec3 p = rightAxis*v.x + upAxis*v.y;
        vec2 ground = p.xy - eye.xy * ((p.z + extents.z)/eye.z);
        vec2 q = ground/max(extents.xy, vec2(.15));
        float fade = smoothstep(.02,.2,eye.z);
        base *= 1. - .62*exp(-dot(q,q)*.8)*fade;
        vec2 cell = ground*4.;
        vec2 width = max(fwidth(cell), vec2(.0001));
        vec2 line = abs(fract(cell+.5)-.5)/width;
        float grid = 1.-smoothstep(.0,1.,min(line.x,line.y));
        base += grid*.043*fade*exp(-.38*dot(ground,ground))*(1.-smoothstep(.1,.45,max(width.x,width.y)));
    }
    outColor = vec4(base,1.);
}
"#;

pub(super) const VERTEX: &str = r#"
#version 330
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=3) in vec3 tint;
layout(location=2) in vec2 texcoord;
out vec3 N, rgb;
out vec2 uv;
uniform mat4 mvp;
void main(){
    N = normal;
    rgb = tint;
    uv = vec2(texcoord.x, 1.-texcoord.y);
    gl_Position = mvp*vec4(position,1.);
}
"#;

pub(super) const SURFACE: &str = r#"
#version 330
in vec3 N, rgb;
in vec2 uv;
out vec4 outColor;
uniform bool mapped, glass;
uniform sampler2D diffuse;
uniform vec3 eye;
void main(){
    vec3 n = dot(N,N) > .0001 ? normalize(N) : vec3(0.,0.,1.);
    if (dot(n,eye) < 0.) n = -n;
    // Lift dark paint in display space while keeping sampled maps in sRGB.
    vec3 base = pow(clamp(rgb,0.,1.), vec3(.68));
    if (mapped) base *= texture(diffuse,uv).rgb;
    if (glass) base = mix(base,vec3(.18,.31,.39),.72);
    vec3 light = normalize(vec3(-.6,.4,1.));
    float key = max(0.,dot(n,light));
    float fill = max(0.,dot(n,normalize(vec3(.8,-.4,.4))));
    float shine = pow(max(dot(n,normalize(light + eye)),0.),36.);
    float edge = pow(1.-clamp(dot(n,eye),0.,1.),3.);
    vec3 lit = base * (.58 + .32*key + .25*fill + .12*n.z);
    // Two softbox strips and a broad ceiling reflected by the clear finish.
    vec3 r = reflect(-eye,n);
    float strip = 1.-smoothstep(.015,.16,abs(r.z-.19));
    float bounce = 1.-smoothstep(.015,.11,abs(r.z+.37));
    float ceiling = smoothstep(.08,.72,r.z);
    float gloss = glass ? .9 : (mapped ? .23 : .69);
    vec3 studio = vec3(.73,.86,1.)*(strip*.42 + ceiling*.18)
                + vec3(1.,.92,.81)*bounce*.17;
    lit += gloss * (studio + shine*.48) + vec3(.74,.87,1.) * edge*.22;
    outColor = vec4(lit,glass ? .47 + edge*.45 : 1.);
}
"#;
