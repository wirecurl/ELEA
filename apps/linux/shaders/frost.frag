#version 440

// Frosted material: the blurred backdrop, tinted and dithered, with a hairline border that is
// brighter along the top edge.

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 viewSize;
    vec2 origin;
    vec2 itemSize;
    float radius;
    vec4 tint;
    float grain;
    float border;
};

layout(binding = 1) uniform sampler2D source;

float roundedBox(vec2 p, vec2 halfSize, float r)
{
    vec2 q = abs(p) - halfSize + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

float hash(vec2 p)
{
    return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453);
}

void main()
{
    vec2 halfSize = itemSize * 0.5;
    vec2 at = qt_TexCoord0 * itemSize;
    float d = roundedBox(at - halfSize, halfSize, radius);
    float coverage = clamp(0.5 - d, 0.0, 1.0);
    if (coverage <= 0.0)
        discard;

    vec3 color = texture(source, clamp((origin + at) / viewSize, vec2(0.0), vec2(1.0))).rgb;
    float luma = dot(color, vec3(0.2126, 0.7152, 0.0722));
    color = mix(vec3(luma), color, 1.2);
    // Colours reach shaders premultiplied by their alpha.
    color = mix(color, tint.a > 0.0 ? tint.rgb / tint.a : tint.rgb, tint.a);
    color += (hash(floor(at)) - 0.5) * grain;

    float edge = smoothstep(1.2, 0.0, -d);
    float top = 1.0 - qt_TexCoord0.y;
    color = mix(color, vec3(1.0), edge * border * (0.35 + 0.65 * top * top));

    fragColor = vec4(color, 1.0) * coverage * qt_Opacity;
}
