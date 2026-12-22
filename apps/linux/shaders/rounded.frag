#version 440

// A picture filling its item as Image.PreserveAspectCrop does, with rounded corners whose edge is
// smoothed over one pixel of the screen.

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 itemSize;
    vec2 paintedSize;
    float radius;
};

layout(binding = 1) uniform sampler2D source;

float roundedBox(vec2 p, vec2 halfSize, float r)
{
    vec2 q = abs(p) - halfSize + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void main()
{
    vec2 at = qt_TexCoord0 * itemSize;
    float d = roundedBox(at - itemSize * 0.5, itemSize * 0.5, radius);
    float coverage = clamp(0.5 - d / max(fwidth(d), 1e-4), 0.0, 1.0);
    if (coverage <= 0.0)
        discard;
    // The painted picture overhangs the item equally on both sides.
    vec2 uv = (at + (paintedSize - itemSize) * 0.5) / paintedSize;
    fragColor = texture(source, uv) * coverage * qt_Opacity;
}
