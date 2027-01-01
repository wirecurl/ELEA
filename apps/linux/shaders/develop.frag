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
    // How many times four masks there are.
    float planes;
    // The light in the haze, and how many stops the photo gets darker without it.
    vec4 haze;
    // The light that each channel of the photo adds, and 1 when that and the tables are in Display P3 instead of sRGB.
    vec3 luminance;
    float isWide;
    // The ends of their brightness ranges, 1 for each of those and of their colour ranges that leaves everything but what it
    // tells, and in a column for each what it adds to detail and exposure.
    vec4 low[2];
    vec4 high[2];
    vec4 invertedRanges[2];
    vec4 invertedTints[2];
    mat4 more[2];
    // What takes a tint to where the colours of their ranges are within 1 of the middle: for every four masks the first
    // number of each, then the second and so on up to the sixth. All of them are 0 without such a range.
    vec4 tinted[12];
    // 1 when the photo is drawn from the light behind it, how many samples the tables have that change that, which of them is
    // the one of the photo, from 1 on or 0 for none, and how many maps of the subject and of the sky the masks are of.
    vec4 sensed;
    // The same for each mask.
    vec4 relit[2];
    // 1 for each that is of the second of those maps.
    vec4 ofSecond[2];
};

layout(binding = 1) uniform highp sampler2D photo;
// The shaper and then the samples, row by row: first of the photo, then of each mask.
layout(binding = 2) uniform highp sampler2D tables;
layout(binding = 3) uniform highp sampler2D map;
layout(binding = 4) uniform highp sampler2D areas;
layout(binding = 5) uniform highp sampler2D fine;
layout(binding = 6) uniform highp sampler2D brightness;
// Four masks in the channels, and the next ones below them. With one of a subject that is without anything of that, and
// below follows the same with all of its own everywhere for each.
layout(binding = 7) uniform highp sampler2D coverage;
// How red a pixel is, and as many rows again for how yellow; a single one while no mask has a range of colours.
layout(binding = 8) uniform highp sampler2D tints;
// The light behind the whole photo in codes, and what the light of the photo is multiplied with by those: as the tables.
layout(binding = 9) uniform highp sampler2D codes;
layout(binding = 10) uniform highp sampler2D relights;
// What tells by the colour of a pixel how far it is of the subject or of the sky, for two of them one below the other; a
// single one while no mask is of any.
layout(binding = 11) uniform highp sampler2D subjects;

const int SHAPER = 256;
// Of the light of Display P3 to that of sRGB, column by column.
const mat3 SHOWN = mat3(1.224940176, -0.042056955, -0.019637555,
                        -0.224940176, 1.042056955, -0.078636046,
                        0.0, 0.0, 1.0982736);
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
const float FADING = 0.2;
const float MAX_EXPOSURE = 5.0;
const float LEAST = 0.002;
const float NEARLY = 0.1;

vec3 texel(highp sampler2D from, int index)
{
    int width = textureSize(from, 0).x;
    return texelFetch(from, ivec2(index % width, index / width), 0).rgb;
}

// Of the table with so many samples that begins at a texel.
vec3 colorAt(highp sampler2D from, int samples, ivec3 cell, int first)
{
    return texel(from, first + SHAPER + 1 + cell.r + samples * (cell.g + samples * cell.b));
}

float shape(highp sampler2D from, float channel, int first)
{
    float place = channel * float(SHAPER);
    int index = min(int(place), SHAPER - 1);
    return mix(texel(from, first + index).r, texel(from, first + index + 1).r, place - float(index));
}

vec3 decode(vec3 color)
{
    return mix(pow((color + 0.055) / 1.055, vec3(2.4)), color / 12.92, lessThanEqual(color, vec3(0.04045)));
}

vec3 encode(vec3 light)
{
    return mix(1.055 * pow(light, vec3(1.0 / 2.4)) - 0.055, light * 12.92, lessThanEqual(light, vec3(0.0031308)));
}

// What a map has for a pixel, between the middles of its cells. Of several of a size below each other it is that `plane`.
vec4 between(highp sampler2D cells, ivec2 pixel, int plane, int planeCount)
{
    ivec2 size = textureSize(cells, 0);
    size.y /= planeCount;
    vec2 place = (vec2(pixel) + 0.5) / vec2(textureSize(photo, 0)) * vec2(size) - 0.5;
    place = clamp(place, vec2(0.0), vec2(size - 1));
    ivec2 first = ivec2(place);
    ivec2 second = min(first + 1, size - 1);
    vec2 part = place - vec2(first);
    first.y += plane * size.y;
    second.y += plane * size.y;
    vec4 above = mix(texelFetch(cells, first, 0), texelFetch(cells, ivec2(second.x, first.y), 0), part.x);
    vec4 below = mix(texelFetch(cells, ivec2(first.x, second.y), 0), texelFetch(cells, second, 0), part.x);
    return mix(above, below, part.y);
}

vec4 between(highp sampler2D cells, ivec2 pixel)
{
    return between(cells, pixel, 0, 1);
}

// Light, or in the last channel how bright it is, without so much `more` haze than what is left.
vec4 clear(vec4 light, vec4 air, float more)
{
    vec4 below = max(air - light, vec4(0.0));
    vec4 veil = more * below * below / (below + EDGE * air);
    vec4 dense = veil / DENSE;
    return light - veil * light / sqrt(sqrt(light * light * light * light + dense * dense * dense * dense + 1e-12));
}

vec3 cleared(vec3 light, float amount, float area, vec4 cell)
{
    if (amount <= 0.0)
        return mix(light, haze.rgb, HAZED * -amount);
    float part = CLEARED * amount * clamp(cell.z * area + cell.w, 0.0, 1.0);
    float whole = dot(light, luminance);
    vec4 without = clear(vec4(light, whole), vec4(haze.rgb, dot(haze.rgb, luminance)), part / (1.0 - part));
    return mix(light * without.a / (whole + 1e-6), without.rgb, TINTED);
}

// How many stops a pixel gets by its detail.
float detailed(vec3 detail, float off, vec2 close)
{
    float clearer = detail.y * CLARITY * off / sqrt(1.0 + (off / CLEAR) * (off / CLEAR));
    float finer = detail.x * (detail.x > 0.0 ? TEXTURE : SMOOTHED) * COARSE * (close.x * 255.0 - 128.0) / 127.0;
    float spared = 1.0 - SPARED * close.y;
    return clearer * (detail.y > 0.0 ? spared : 1.0) + finer * (detail.x > 0.0 ? spared : 1.0)
        + REPAID * haze.a * max(detail.z, 0.0);
}

// How many stops a pixel gets by the light of the area around it, which follows from its own.
float evened(float own, float exposure, vec3 cell)
{
    float area = cell.x * own + cell.y;
    float seen = area + exposure;
    float lift = LIFT * smoothstep(0.0, DEEP, -seen) * (1.0 - smoothstep(DEEP, DEEP + FADE, -seen));
    float shown = (lift + RELIEF * clamp(own - area, -1.5, 1.5)) * (1.0 - cell.z);
    return evenLight * (shown - HOLD * smoothstep(0.0, HIGH, seen));
}

// The colour of light that gets so many stops, in a photo with this exposure.
vec3 lit(vec3 light, float stops, float exposure)
{
    float gain = exp2(stops);
    float most = min(max(light.r, max(light.g, light.b)) * exp2(exposure), 1.0);
    return encode(min(light * gain / (1.0 + most * (gain - 1.0)), 1.0));
}

// How far a pixel is of one of so many subjects.
float partOf(int index, int count, ivec2 pixel, vec3 light)
{
    float part = dot(between(subjects, pixel, index, count), vec4(sqrt(light), 1.0));
    return clamp((part - NEARLY) / (1.0 - 2.0 * NEARLY), 0.0, 1.0);
}

// How much of four masks there is where the photo is so bright.
vec4 left(int plane, float bright)
{
    vec4 within = smoothstep(0.0, 1.0, 1.0 + (bright - low[plane]) / FADING)
        * (1.0 - smoothstep(0.0, 1.0, (bright - high[plane]) / FADING));
    return abs(invertedRanges[plane] - within);
}

// How much of four masks there is where the photo has such a tint.
vec4 leftIn(int plane, vec2 tint)
{
    int first = 6 * plane;
    vec4 along = tinted[first] * tint.x + tinted[first + 1] * tint.y + tinted[first + 2];
    vec4 across = tinted[first + 3] * tint.x + tinted[first + 4] * tint.y + tinted[first + 5];
    vec4 within = 1.0 - smoothstep(0.0, 1.0, sqrt(along * along + across * across) - 1.0);
    return abs(invertedTints[plane] - within);
}

// Between the four corners of the tetrahedron of a cell that a colour lies in.
vec3 lookedUp(highp sampler2D from, int samples, vec3 color, int first)
{
    vec3 place = vec3(shape(from, color.r, first), shape(from, color.g, first), shape(from, color.b, first))
        * float(samples - 1);
    ivec3 start = min(ivec3(place), ivec3(samples - 2));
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
    return colorAt(from, samples, start, first) * (1.0 - parts.x)
        + colorAt(from, samples, start + one, first) * (parts.x - parts.y)
        + colorAt(from, samples, start + two, first) * (parts.y - parts.z)
        + colorAt(from, samples, start + 1, first) * parts.z;
}

// How many texels a table takes.
int lengthOf(int samples)
{
    return SHAPER + 1 + samples * samples * samples;
}

// What the tables have of so many stops: a darker exposure is one of the light behind the photo where there is that.
float exposed(float stops)
{
    return sensed.x > 0.0 ? max(stops, 0.0) : stops;
}

// The light of the photo after what one of the tables, from 1 on, changes in that behind it.
vec3 changed(vec3 light, float relight, vec3 code)
{
    int samples = int(sensed.y);
    vec3 change = lookedUp(relights, samples, code, (int(relight) - 1) * lengthOf(samples));
    return clamp((light + LEAST) * change - LEAST, 0.0, 1.0);
}

void main()
{
    ivec2 size = textureSize(photo, 0);
    ivec2 pixel = clamp(ivec2(floor(at * vec2(size))), ivec2(0), size - 1);
    vec3 color = texelFetch(photo, pixel, 0).rgb;
    vec3 light = decode(color);
    float whole = dot(light, luminance);
    vec4 here = vec4(detail, exposure);
    vec4 parts[2];
    int planeCount = int(planes);
    if (planeCount > 0) {
        vec2 cell = between(brightness, pixel).rg;
        float bright = clamp(cell.r * sqrt(whole) + cell.g, 0.0, 1.0);
        bool hasTints = textureSize(tints, 0).y > 1;
        vec2 tint = vec2(0.0);
        if (hasTints) {
            vec4 roots = vec4(sqrt(light), 1.0);
            tint = vec2(dot(between(tints, pixel, 0, 2), roots), dot(between(tints, pixel, 1, 2), roots));
        }
        int subjectCount = int(sensed.w);
        int sheets = subjectCount > 0 ? 2 * planeCount : planeCount;
        float first = subjectCount > 0 ? partOf(0, subjectCount, pixel, light) : 0.0;
        float second = subjectCount > 1 ? partOf(1, subjectCount, pixel, light) : 0.0;
        for (int plane = 0; plane < planeCount; ++plane) {
            vec4 there = between(coverage, pixel, plane, sheets);
            if (subjectCount > 0) {
                vec4 part = mix(vec4(first), vec4(second), ofSecond[plane]);
                there = mix(there, between(coverage, pixel, planeCount + plane, sheets), part);
            }
            parts[plane] = there * left(plane, bright);
            if (hasTints)
                parts[plane] *= leftIn(plane, tint);
            here += more[plane] * parts[plane];
        }
        here = clamp(here, vec4(-1.0, -1.0, -1.0, -MAX_EXPOSURE), vec4(1.0, 1.0, 1.0, MAX_EXPOSURE));
    }
    bool changes = evenLight > 0.0 || here.xyz != vec3(0.0);
    float stops = 0.0;
    if (changes) {
        float own = log2(whole + BLACK) - MIDDLE;
        if (here.xyz != vec3(0.0)) {
            vec4 cell = between(areas, pixel);
            float area = cell.x * own + cell.y;
            stops += detailed(here.xyz, own - area, between(fine, pixel).rg);
            light = cleared(light, here.z, area, cell);
        }
        if (evenLight > 0.0)
            stops += evened(own, here.w, between(map, pixel).rgb);
    }
    // In whole steps, as the crate has it: where little light was behind a place, half a one changes a lot.
    vec3 code = sensed.x > 0.0 ? floor(between(codes, pixel).rgb * 255.0 + 0.5) / 255.0 : vec3(0.0);
    bool isRelit = sensed.z > 0.0;
    vec3 own = isRelit ? changed(light, sensed.z, code) : light;
    int samples = int(tableSize);
    vec3 plain = lookedUp(tables, samples, changes || isRelit ? lit(own, stops, exposed(exposure)) : color, 0);
    vec3 drawn = plain;
    for (int plane = 0; plane < planeCount; ++plane) {
        for (int index = 0; index < 4; ++index) {
            float part = parts[plane][index];
            if (part > 0.0) {
                float relight = relit[plane][index];
                vec3 there = relight > 0.0 ? changed(light, relight, code) : light;
                vec3 given = changes || relight > 0.0
                    ? lit(there, stops, exposed(exposure + more[plane][index].w))
                    : color;
                drawn += part * (lookedUp(tables, samples, given, (1 + 4 * plane + index) * lengthOf(samples)) - plain);
            }
        }
    }
    drawn = clamp(drawn, 0.0, 1.0);
    if (isWide > 0.0)
        drawn = encode(clamp(SHOWN * decode(drawn), 0.0, 1.0));
    fragColor = vec4(drawn, 1.0) * opacity;
}
