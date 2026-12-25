#version 440
precision highp float;
precision highp int;

// A photo in its light and colour: what Darkroom::drawn() does to each pixel in crates/library, by the table and the
// maps of crates/color, whose constants these are.

layout(location = 0) in vec2 at;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 matrix;
    float opacity;
    float tableSize;
    // 0 to 1, and in stops.
    float evenLight;
    float exposure;
    // Texture, clarity and dehazing, -1 to 1.
    vec3 detail;
    // The light in the haze, and how many stops the photo gets darker without it.
    vec4 haze;
};

layout(binding = 1) uniform highp sampler2D photo;
// The shaper and then the samples, row by row.
layout(binding = 2) uniform highp sampler2D table;
layout(binding = 3) uniform highp sampler2D map;
layout(binding = 4) uniform highp sampler2D areas;
layout(binding = 5) uniform highp sampler2D fine;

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
const float CLARITY = 1.0;
const float CLEAR = 1.4;
const float TEXTURE = 1.6;
const float SMOOTHED = 0.85;
const float COARSE = 0.5;
const float SPARED = 0.5;
const float CLEARED = 0.8;
const float DENSE = 0.85;
const float EDGE = 0.15;
const float TINTED = 0.6;
const float REPAID = 0.6;
const float HAZED = 0.3;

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

// What a map has for a pixel, between the middles of its cells.
vec4 between(highp sampler2D cells, ivec2 pixel)
{
    ivec2 size = textureSize(cells, 0);
    vec2 place = (vec2(pixel) + 0.5) / vec2(textureSize(photo, 0)) * vec2(size) - 0.5;
    place = clamp(place, vec2(0.0), vec2(size - 1));
    ivec2 first = ivec2(place);
    ivec2 second = min(first + 1, size - 1);
    vec2 part = place - vec2(first);
    vec4 above = mix(texelFetch(cells, first, 0), texelFetch(cells, ivec2(second.x, first.y), 0), part.x);
    vec4 below = mix(texelFetch(cells, ivec2(first.x, second.y), 0), texelFetch(cells, second, 0), part.x);
    return mix(above, below, part.y);
}

// Light, or in the last channel how bright it is, without so much `more` haze than what is left.
vec4 clear(vec4 light, vec4 air, float more)
{
    vec4 below = max(air - light, vec4(0.0));
    vec4 veil = more * below * below / (below + EDGE * air);
    vec4 dense = veil / DENSE;
    return light - veil * light / sqrt(sqrt(light * light * light * light + dense * dense * dense * dense + 1e-12));
}

vec3 cleared(vec3 light, float area, vec4 cell)
{
    if (detail.z <= 0.0)
        return mix(light, haze.rgb, HAZED * -detail.z);
    float part = CLEARED * detail.z * clamp(cell.z * area + cell.w, 0.0, 1.0);
    float whole = dot(light, LUMINANCE);
    vec4 without = clear(vec4(light, whole), vec4(haze.rgb, dot(haze.rgb, LUMINANCE)), part / (1.0 - part));
    return mix(light * without.a / (whole + 1e-6), without.rgb, TINTED);
}

// How many stops a pixel gets by its detail.
float detailed(float off, vec2 close)
{
    float clearer = detail.y * CLARITY * off / sqrt(1.0 + (off / CLEAR) * (off / CLEAR));
    float finer = detail.x * (detail.x > 0.0 ? TEXTURE : SMOOTHED) * COARSE * (close.x * 255.0 - 128.0) / 127.0;
    float spared = 1.0 - SPARED * close.y;
    return clearer * (detail.y > 0.0 ? spared : 1.0) + finer * (detail.x > 0.0 ? spared : 1.0)
        + REPAID * haze.a * max(detail.z, 0.0);
}

// How many stops a pixel gets by the light of the area around it, which follows from its own.
float evened(float own, vec3 cell)
{
    float area = cell.x * own + cell.y;
    float seen = area + exposure;
    float lift = LIFT * smoothstep(0.0, DEEP, -seen) * (1.0 - smoothstep(DEEP, DEEP + FADE, -seen));
    float shown = (lift + RELIEF * clamp(own - area, -1.5, 1.5)) * (1.0 - cell.z);
    return evenLight * (shown - HOLD * smoothstep(0.0, HIGH, seen));
}

vec3 local(vec3 color, ivec2 pixel)
{
    vec3 light = decode(color);
    float own = log2(dot(light, LUMINANCE) + BLACK) - MIDDLE;
    float more = 0.0;
    if (detail != vec3(0.0)) {
        vec4 cell = between(areas, pixel);
        float area = cell.x * own + cell.y;
        more += detailed(own - area, between(fine, pixel).rg);
        light = cleared(light, area, cell);
    }
    if (evenLight > 0.0)
        more += evened(own, between(map, pixel).rgb);
    float gain = exp2(more);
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
    if (evenLight > 0.0 || detail != vec3(0.0))
        color = local(color, pixel);
    fragColor = vec4(lookedUp(color), 1.0) * opacity;
}
