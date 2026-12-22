#version 440

// A soft, dark wash of a photo's colours: a wide blur of a tiny copy, dithered so the gentle
// gradients do not band.

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 itemSize;
    float brightness;
    float saturation;
};

layout(binding = 1) uniform sampler2D source;

float hash(vec2 p)
{
    return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453);
}

void main()
{
    vec3 sum = vec3(0.0);
    float weight = 0.0;
    for (int i = -3; i <= 3; ++i) {
        for (int j = -3; j <= 3; ++j) {
            vec2 offset = vec2(float(i), float(j)) * 0.045;
            float w = exp(-dot(offset, offset) * 120.0);
            sum += texture(source, clamp(qt_TexCoord0 + offset, vec2(0.0), vec2(1.0))).rgb * w;
            weight += w;
        }
    }
    vec3 color = sum / weight;
    float luma = dot(color, vec3(0.2126, 0.7152, 0.0722));
    color = mix(vec3(luma), color, saturation) * brightness;

    vec2 centered = qt_TexCoord0 - 0.5;
    color *= 1.0 - dot(centered, centered) * 0.9;
    color += (hash(qt_TexCoord0 * itemSize) - 0.5) / 128.0;

    fragColor = vec4(max(color, vec3(0.0)), 1.0) * qt_Opacity;
}
