#version 440

// Darkens everything but what `lit` covers.

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float darkness;
};

layout(binding = 1) uniform sampler2D lit;

void main()
{
    fragColor = vec4(0.0, 0.0, 0.0, (1.0 - texture(lit, qt_TexCoord0).a) * darkness * qt_Opacity);
}
