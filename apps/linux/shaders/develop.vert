#version 440

layout(location = 0) in vec4 vertex;
layout(location = 1) in vec2 place;
layout(location = 0) out vec2 at;

layout(std140, binding = 0) uniform buf {
    mat4 matrix;
    float opacity;
    float tableSize;
    float evenLight;
    float exposure;
    vec3 detail;
    float planes;
    vec4 haze;
    vec4 low[2];
    vec4 high[2];
    mat4 more[2];
};

void main()
{
    at = place;
    gl_Position = matrix * vertex;
}
