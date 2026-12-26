#version 440
precision highp float;

// Lays grain over a picture, as GrainPattern::apply_8() does in crates/color.

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    // 0 to 1
    float amount;
    // The pixels of the screen that the picture covers, and how many whole ones there are of it and of the pattern.
    vec2 covered;
    vec2 size;
};

layout(binding = 1) uniform highp sampler2D picture;
// 256th parts of a step of 255 above 32768, in a high and a low byte.
layout(binding = 2) uniform highp sampler2D pattern;

const vec3 LUMINANCE = vec3(0.21263900587151036, 0.7151686787677559, 0.07219231536073371);
// The picture may begin between two pixels of the screen. Halfway, their middles would fall on the edges of its own.
const float OFF_THE_EDGE = 0.01;

void main()
{
    vec2 place = (min(floor(qt_TexCoord0 * covered + OFF_THE_EDGE), size - 1.0) + 0.5) / size;
    vec4 pixel = texture(picture, place);
    vec2 bytes = floor(texture(pattern, place).rg * 255.0 + 0.5);
    float step = (bytes.x * 256.0 + bytes.y - 32768.0) / 256.0 / 255.0 * amount;
    float light = dot(pixel.rgb, LUMINANCE);
    vec3 room = min(pixel.rgb, 1.0 - pixel.rgb);
    fragColor = vec4(pixel.rgb + clamp(vec3(4.0 * light * (1.0 - light) * step), -room, room), pixel.a) * qt_Opacity;
}
