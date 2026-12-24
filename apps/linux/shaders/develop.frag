#version 440
precision highp float;
precision highp int;

// A photo in its light and colour: what Darkroom::drawn() does to each pixel in crates/library, by the table and the map
// of crates/color, whose constants these are.

layout(location = 0) in vec2 at;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 matrix;
    float opacity;
    float tableSize;
    // 0 to 1, and in stops.
    float evenLight;
    float exposure;
};

layout(binding = 1) uniform highp sampler2D photo;
// The shaper and then the samples, row by row.
layout(binding = 2) uniform highp sampler2D table;
layout(binding = 3) uniform highp sampler2D map;

const int SHAPER = 256;
const vec3 LUMINANCE = vec3(0.21263900587151036, 0.7151686787677559, 0.07219231536073371);
const float MIDDLE = -2.47;
const float BLACK = 0.002;
const float LIFT = 1.9;
const float HOLD = 0.7;
const float DEEP = 4.2;
const float FADE = 4.5;
const float HIGH = 2.2;
const float RELIEF = 0.2;

vec3 texel(int index)
{
    int width = textureSize(table, 0).x;
    return texelFetch(table, ivec2(index % width, index / width), 0).rgb;
}

vec3 colorAt(ivec3 cell)
{
    int size = int(tableSize);
    return texel(SHAPER + 1 + cell.r + size * (cell.g + size * cell.b));
}

float shape(float channel)
{
    float place = channel * float(SHAPER);
    int index = min(int(place), SHAPER - 1);
    return mix(texel(index).r, texel(index + 1).r, place - float(index));
}

vec3 decode(vec3 color)
{
    return mix(pow((color + 0.055) / 1.055, vec3(2.4)), color / 12.92, lessThanEqual(color, vec3(0.04045)));
}

vec3 encode(vec3 light)
{
    return mix(1.055 * pow(light, vec3(1.0 / 2.4)) - 0.055, light * 12.92, lessThanEqual(light, vec3(0.0031308)));
}

// How the light of the area around a pixel follows from its own.
vec3 areaAt(ivec2 pixel)
{
    ivec2 cells = textureSize(map, 0);
    vec2 place = (vec2(pixel) + 0.5) / vec2(textureSize(photo, 0)) * vec2(cells) - 0.5;
    place = clamp(place, vec2(0.0), vec2(cells - 1));
    ivec2 first = ivec2(place);
    ivec2 second = min(first + 1, cells - 1);
    vec2 part = place - vec2(first);
    vec3 above = mix(texelFetch(map, first, 0).rgb, texelFetch(map, ivec2(second.x, first.y), 0).rgb, part.x);
    vec3 below = mix(texelFetch(map, ivec2(first.x, second.y), 0).rgb, texelFetch(map, second, 0).rgb, part.x);
    return mix(above, below, part.y);
}

vec3 evened(vec3 color, ivec2 pixel)
{
    vec3 light = decode(color);
    vec3 cell = areaAt(pixel);
    float own = log2(dot(light, LUMINANCE) + BLACK) - MIDDLE;
    float area = cell.x * own + cell.y;
    float seen = area + exposure;
    float lift = LIFT * smoothstep(0.0, DEEP, -seen) * (1.0 - smoothstep(DEEP, DEEP + FADE, -seen));
    float shown = (lift + RELIEF * clamp(own - area, -1.5, 1.5)) * (1.0 - cell.z);
    float gain = exp2(evenLight * (shown - HOLD * smoothstep(0.0, HIGH, seen)));
    float most = min(max(light.r, max(light.g, light.b)) * exp2(exposure), 1.0);
    return encode(min(light * gain / (1.0 + most * (gain - 1.0)), 1.0));
}

// Between the four corners of the tetrahedron of a cell that a colour lies in.
vec3 lookedUp(vec3 color)
{
    vec3 place = vec3(shape(color.r), shape(color.g), shape(color.b)) * (tableSize - 1.0);
    ivec3 start = min(ivec3(place), ivec3(int(tableSize) - 2));
    vec3 p = place - vec3(start);
    ivec3 one;
    ivec3 two;
    vec3 parts;
    if (p.r >= p.g) {
        if (p.g >= p.b) {
            one = ivec3(1, 0, 0);
            two = ivec3(1, 1, 0);
            parts = p.rgb;
        } else if (p.r >= p.b) {
            one = ivec3(1, 0, 0);
            two = ivec3(1, 0, 1);
            parts = p.rbg;
        } else {
            one = ivec3(0, 0, 1);
            two = ivec3(1, 0, 1);
            parts = p.brg;
        }
    } else if (p.r >= p.b) {
        one = ivec3(0, 1, 0);
        two = ivec3(1, 1, 0);
        parts = p.grb;
    } else if (p.g >= p.b) {
        one = ivec3(0, 1, 0);
        two = ivec3(0, 1, 1);
        parts = p.gbr;
    } else {
        one = ivec3(0, 0, 1);
        two = ivec3(0, 1, 1);
        parts = p.bgr;
    }
    return colorAt(start) * (1.0 - parts.x) + colorAt(start + one) * (parts.x - parts.y)
        + colorAt(start + two) * (parts.y - parts.z) + colorAt(start + 1) * parts.z;
}

void main()
{
    ivec2 size = textureSize(photo, 0);
    ivec2 pixel = clamp(ivec2(floor(at * vec2(size))), ivec2(0), size - 1);
    vec3 color = texelFetch(photo, pixel, 0).rgb;
    if (evenLight > 0.0)
        color = evened(color, pixel);
    fragColor = vec4(lookedUp(color), 1.0) * opacity;
}
