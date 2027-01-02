// An edit while it is made: what crates/color does, whose numbers a test compares. First what depends on the place, as in
// its local.rs, even.rs and raw.rs, then the table of lut.rs, and last the corners of vignette.rs and the grain of grain.rs.

#include <metal_stdlib>
using namespace metal;

constant float MIDDLE = -2.47;
constant float BLACK = 0.002;
constant float LEAST = 0.002;
constant float LIFT = 1.9;
constant float HOLD = 0.7;
constant float DEEP = 4.2;
constant float FADE = 4.5;
constant float HIGH = 2.2;
constant float RELIEF = 0.2;
constant float CLARITY = 1.0;
constant float CLEAR = 1.4;
constant float TEXTURE = 1.6;
constant float SMOOTHED = 0.85;
constant float COARSE = 0.5;
constant float SPARED = 0.5;
constant float CLEARED = 0.8;
constant float DENSE = 0.85;
constant float EDGE = 0.15;
constant float TINTED = 0.6;
constant float REPAID = 0.6;
constant float HAZED = 0.3;
constant float FADING = 0.2;
constant float MAX_EXPOSURE = 5.0;
constant uint MOST_MASKS = 8;
// Of those that masks of one edit are of.
constant uint MOST_SUBJECTS = 2;
// As `NEARLY` of the core: what is this close to none or all of a subject is that.
constant float NEARLY = 0.1;

// As `DevelopNumbers` in Swift.
struct Numbers {
    // From a pixel of the target to the place in the photo.
    float3x3 framing;
    // And to the one in what the edit leaves of it.
    float3x3 placing;
    float3x3 toSrgb;
    // Of the space the photo and the table are in, and of sRGB.
    float3 luminance;
    float3 shownLuminance;
    // The light in the haze, and how many stops the photo gets darker without it.
    float4 haze;
    // Texture, clarity and dehazing, -1 to 1, and exposure in stops.
    float4 amounts;
    // Across, down, power and depth of the corners, and where they start and are whole.
    float4 corners;
    float2 edge;
    float2 grainSize;
    // From the place in the photo to the one in its close-up: what to take off, and then how many times as much. 0 if none.
    float2 closeUpOrigin;
    float2 closeUpTimes;
    float evenLight;
    float grain;
    // Of the table, and of the one that changes the light behind the photo: 0 if none does.
    uint samples;
    uint relightSamples;
    // Of both of them.
    uint shapes;
    uint masks;
    uint subjects;
    bool isWide;
    // Whether a darker exposure is one of that light.
    bool isLit;
    // Whether the photo shows up to its edges, and nothing beside it.
    bool isOpen;
    bool hasCodes;
    bool hasBrightness;
    bool hasTints;
};

// As `DevelopMask` in Swift.
struct Mask {
    // What it adds to the amounts.
    float4 more;
    // What takes a tint and 1 to where the colours it is left in are within 1 of the middle.
    float3 along;
    float3 beside;
    // The brightness it is left in.
    float low;
    float high;
    // 1 for what is left in all but these, else 0.
    float isRangeInverted;
    float isTintInverted;
    // As in `Numbers`.
    uint relightSamples;
    // Which one it is of: 0 if none.
    uint subject;
};

constexpr sampler smooth(coord::normalized, address::clamp_to_edge, filter::linear);
constexpr sampler shrunk(coord::normalized, address::clamp_to_edge, filter::linear, mip_filter::linear);

static float3 decode(float3 color)
{
    return select(pow((color + 0.055) / 1.055, 2.4), color / 12.92, color <= 0.04045);
}

static float3 encode(float3 light)
{
    return select(1.055 * pow(light, 1.0 / 2.4) - 0.055, light * 12.92, light <= 0.0031308);
}

// Light, or in the last channel how bright it is, without so much `more` haze than what is left.
static float4 clear(float4 light, float4 air, float more)
{
    float4 below = max(air - light, 0.0);
    float4 veil = more * below * below / (below + EDGE * air);
    float4 dense = veil / DENSE;
    return light - veil * light / sqrt(sqrt(light * light * light * light + dense * dense * dense * dense + 1e-12));
}

static float3 cleared(float3 light, float amount, float area, float4 cell, constant Numbers &numbers)
{
    float3 air = numbers.haze.rgb;
    if (amount <= 0.0)
        return mix(light, air, HAZED * -amount);
    float part = CLEARED * amount * saturate(cell.z * area + cell.w);
    float whole = dot(light, numbers.luminance);
    float4 without = clear(float4(light, whole), float4(air, dot(air, numbers.luminance)), part / (1.0 - part));
    return mix(light * without.a / (whole + 1e-6), without.rgb, TINTED);
}

// How many stops a pixel gets by its detail.
static float detailed(float3 detail, float off, float2 close, float lost)
{
    float clearer = detail.y * CLARITY * off / sqrt(1.0 + (off / CLEAR) * (off / CLEAR));
    float finer = detail.x * (detail.x > 0.0 ? TEXTURE : SMOOTHED) * COARSE * (close.x * 255.0 - 128.0) / 127.0;
    float spared = 1.0 - SPARED * close.y;
    return clearer * (detail.y > 0.0 ? spared : 1.0) + finer * (detail.x > 0.0 ? spared : 1.0)
        + REPAID * lost * max(detail.z, 0.0);
}

// How many stops a pixel gets by the light of the area around it, which follows from its own.
static float evened(float own, float exposure, float3 cell, float amount)
{
    float area = cell.x * own + cell.y;
    float seen = area + exposure;
    float lift = LIFT * smoothstep(0.0, DEEP, -seen) * (1.0 - smoothstep(DEEP, DEEP + FADE, -seen));
    float shown = (lift + RELIEF * clamp(own - area, -1.5, 1.5)) * (1.0 - cell.z);
    return amount * (shown - HOLD * smoothstep(0.0, HIGH, seen));
}

// The colour of light that gets so many stops, in a photo with this exposure.
static float3 lit(float3 light, float stops, float exposure)
{
    float gain = exp2(stops);
    float most = min(max3(light.r, light.g, light.b) * exp2(exposure), 1.0);
    return encode(min(light * gain / (1.0 + most * (gain - 1.0)), 1.0));
}

static float shaped(float channel, constant float *shaper, uint shapes)
{
    float place = channel * float(shapes);
    uint index = min(uint(place), shapes - 1);
    return mix(shaper[index], shaper[index + 1], place - float(index));
}

// Between the four corners of the tetrahedron of a cell that a colour lies in.
static float3 lookedUp(float3 color, texture3d<float> table, uint samples, constant float *shaper, uint shapes)
{
    float3 place = float3(shaped(color.r, shaper, shapes), shaped(color.g, shaper, shapes), shaped(color.b, shaper, shapes))
        * float(samples - 1);
    uint3 start = min(uint3(place), uint3(samples - 2));
    float3 p = place - float3(start);
    bool3 ahead = p >= p.gbr;
    // The side that is furthest along comes first, the one that is least last.
    uint3 one;
    uint3 two;
    float3 parts;
    if (ahead.x) {
        if (ahead.y) {
            one = uint3(1, 0, 0), two = uint3(1, 1, 0), parts = p.rgb;
        } else if (!ahead.z) {
            one = uint3(1, 0, 0), two = uint3(1, 0, 1), parts = p.rbg;
        } else {
            one = uint3(0, 0, 1), two = uint3(1, 0, 1), parts = p.brg;
        }
    } else if (!ahead.z) {
        one = uint3(0, 1, 0), two = uint3(1, 1, 0), parts = p.grb;
    } else if (ahead.y) {
        one = uint3(0, 1, 0), two = uint3(0, 1, 1), parts = p.gbr;
    } else {
        one = uint3(0, 0, 1), two = uint3(0, 1, 1), parts = p.bgr;
    }
    return table.read(start).rgb * (1.0 - parts.x) + table.read(start + one).rgb * (parts.x - parts.y)
        + table.read(start + two).rgb * (parts.y - parts.z) + table.read(start + 1).rgb * parts.z;
}

// The light of the photo after what a table changes in that behind it.
static float3 relit(float3 light, float3 code, texture3d<float> table, uint samples, constant float *shaper, uint shapes)
{
    return saturate((light + LEAST) * lookedUp(code, table, samples, shaper, shapes) - LEAST);
}

// How much the brightness and the tint of a place leave of a mask.
static float left(constant Mask &mask, float bright, float2 tint)
{
    float within = smoothstep(0.0, 1.0, 1.0 + (bright - mask.low) / FADING)
        * (1.0 - smoothstep(0.0, 1.0, (bright - mask.high) / FADING));
    float2 off = float2(dot(mask.along, float3(tint, 1.0)), dot(mask.beside, float3(tint, 1.0)));
    float near = 1.0 - smoothstep(0.0, 1.0, length(off) - 1.0);
    return abs(mask.isRangeInverted - within) * abs(mask.isTintInverted - near);
}

static float3 cornered(float3 color, float2 place, constant Numbers &numbers)
{
    float4 corners = numbers.corners;
    if (corners.w == 0.0)
        return color;
    float2 from = pow(abs(place * 2.0 - 1.0), corners.z);
    float far = pow(min(dot(from, corners.xy), 1.0), 1.0 / corners.z);
    float part = abs(corners.w) * smoothstep(numbers.edge.x, numbers.edge.y, far);
    return mix(color, corners.w < 0.0 ? 1.0 : 0.0, part);
}

static float moved(texture2d<float> pattern, float2 cell)
{
    float2 bytes = round(pattern.read(uint2(clamp(cell, 0.0, float2(pattern.get_width(), pattern.get_height()) - 1.0))).rg * 255.0);
    return (bytes.x * 256.0 + bytes.y - 32768.0) / 256.0 / 255.0;
}

static float3 grained(float3 color, float2 place, texture2d<float> pattern, constant Numbers &numbers)
{
    if (numbers.grain == 0.0)
        return color;
    float2 at = place * numbers.grainSize - 0.5;
    float2 cell = floor(at);
    float2 part = at - cell;
    float upper = mix(moved(pattern, cell), moved(pattern, cell + float2(1.0, 0.0)), part.x);
    float lower = mix(moved(pattern, cell + float2(0.0, 1.0)), moved(pattern, cell + 1.0), part.x);
    float move = mix(upper, lower, part.y) * numbers.grain;
    float light = dot(color, numbers.shownLuminance);
    float3 room = min(color, 1.0 - color);
    return color + clamp(float3(4.0 * light * (1.0 - light) * move), -room, room);
}

// The photo at a place, in more pixels where there are some.
static float3 photographed(float2 at, texture2d<float> photo, texture2d<float> closeUp, constant Numbers &numbers)
{
    float2 across = dfdx(at);
    float2 down = dfdy(at);
    float2 times = numbers.closeUpTimes;
    float2 near = (at - numbers.closeUpOrigin) * times;
    if (times.x > 0.0 && all(near >= 0.0) && all(near <= 1.0))
        return closeUp.sample(shrunk, near, gradient2d(across * times, down * times)).rgb;
    return photo.sample(shrunk, at, gradient2d(across, down)).rgb;
}

struct Corner {
    float4 position [[position]];
};

// One triangle over all of the target; the scissors leave what is shown.
vertex Corner developVertex(uint index [[vertex_id]])
{
    return { float4(index == 1 ? 3.0 : -1.0, index == 2 ? -3.0 : 1.0, 0.0, 1.0) };
}

fragment float4 developFragment(Corner in [[stage_in]], constant Numbers &numbers [[buffer(0)]],
                                constant float *shaper [[buffer(1)]], texture2d<float> photo [[texture(0)]],
                                texture3d<float> table [[texture(1)]], texture2d<float> lightMap [[texture(2)]],
                                texture2d<float> areas [[texture(3)]], texture2d<float> fine [[texture(4)]],
                                texture2d<float> pattern [[texture(5)]], texture2d<float> closeUp [[texture(6)]],
                                constant float *relightShaper [[buffer(2)]], texture3d<float> relight [[texture(7)]],
                                texture2d<float> codes [[texture(8)]], constant Mask *masks [[buffer(3)]],
                                // Those of the tables of all masks, and then those of what changes the light behind them.
                                constant float *maskShapers [[buffer(4)]],
                                texture2d<float> brightness [[texture(9)]], texture2d<float> reds [[texture(10)]],
                                texture2d<float> yellows [[texture(11)]],
                                array<texture2d<float>, MOST_SUBJECTS> edges [[texture(12)]],
                                array<texture2d<float>, MOST_MASKS> covers [[texture(14)]],
                                array<texture3d<float>, MOST_MASKS> maskTables [[texture(22)]],
                                // The simulator lets none begin later.
                                array<texture3d<float>, MOST_MASKS> maskRelights [[texture(30)]])
{
    float3 spot = float3(in.position.xy, 1.0);
    float2 place = (numbers.placing * spot).xy;
    float3 there = numbers.framing * spot;
    float2 at = there.xy / there.z;
    float3 pixel = photographed(at, photo, closeUp, numbers);
    float3 light = decode(pixel);
    float whole = dot(light, numbers.luminance);
    float4 amounts = numbers.amounts;
    float parts[MOST_MASKS];
    if (numbers.masks > 0) {
        float bright = 0.0;
        if (numbers.hasBrightness) {
            float2 cell = brightness.sample(smooth, at).xy;
            bright = saturate(cell.x * sqrt(whole) + cell.y);
        }
        float2 tint = 0.0;
        if (numbers.hasTints) {
            float4 roots = float4(sqrt(light), 1.0);
            tint = float2(dot(reds.sample(smooth, at), roots), dot(yellows.sample(smooth, at), roots));
        }
        // How much the place is of each subject, and nothing of none.
        float found[MOST_SUBJECTS + 1] = { 0.0 };
        for (uint index = 0; index < numbers.subjects; index++) {
            float part = dot(edges[index].sample(smooth, at), float4(sqrt(light), 1.0));
            found[index + 1] = saturate((part - NEARLY) / (1.0 - 2.0 * NEARLY));
        }
        for (uint index = 0; index < numbers.masks; index++) {
            float2 cover = covers[index].sample(smooth, at).rg;
            parts[index] = mix(cover.x, cover.y, found[masks[index].subject]) * left(masks[index], bright, tint);
            amounts += parts[index] * masks[index].more;
        }
        amounts = clamp(amounts, float4(-1.0, -1.0, -1.0, -MAX_EXPOSURE), float4(1.0, 1.0, 1.0, MAX_EXPOSURE));
    }
    bool hasDetail = any(amounts.xyz != 0.0);
    bool changes = hasDetail || numbers.evenLight > 0.0;
    float stops = 0.0;
    if (changes) {
        float own = log2(whole + BLACK) - MIDDLE;
        if (hasDetail) {
            float4 cell = areas.sample(smooth, at);
            float area = cell.x * own + cell.y;
            stops += detailed(amounts.xyz, own - area, fine.sample(smooth, at).rg, numbers.haze.a);
            light = cleared(light, amounts.z, area, cell, numbers);
        }
        if (numbers.evenLight > 0.0)
            stops += evened(own, amounts.w, lightMap.sample(smooth, at).rgb, numbers.evenLight);
    }
    bool isRelit = numbers.relightSamples > 0;
    // In whole steps, as the core has it: where little light was behind a place, half a one changes a lot.
    float3 code = numbers.hasCodes ? round(codes.sample(shrunk, at).rgb * 255.0) / 255.0 : 0.0;
    float3 own = isRelit ? relit(light, code, relight, numbers.relightSamples, relightShaper, numbers.shapes) : light;
    float exposure = numbers.amounts.w;
    float3 given = changes || isRelit ? lit(own, stops, numbers.isLit ? max(exposure, 0.0) : exposure) : pixel;
    float3 plain = lookedUp(given, table, numbers.samples, shaper, numbers.shapes);
    float3 color = plain;
    for (uint index = 0; index < numbers.masks; index++) {
        if (parts[index] <= 0.0)
            continue;
        constant float *its = maskShapers + index * (numbers.shapes + 1);
        uint samples = masks[index].relightSamples;
        float3 there = light;
        if (samples > 0)
            there = relit(light, code, maskRelights[index], samples, its + numbers.masks * (numbers.shapes + 1), numbers.shapes);
        float together = exposure + masks[index].more.w;
        given = changes || samples > 0 ? lit(there, stops, numbers.isLit ? max(together, 0.0) : together) : pixel;
        color += parts[index] * (lookedUp(given, maskTables[index], numbers.samples, its, numbers.shapes) - plain);
    }
    color = saturate(color);
    // In whole steps, as the core hands it on. In the dark one step of Display P3 is many of sRGB.
    if (numbers.isWide)
        color = saturate(encode(saturate(numbers.toSrgb * decode(round(color * 255.0) / 255.0))));
    color = cornered(color, place, numbers);
    color = grained(color, place, pattern, numbers);
    if (!numbers.isOpen)
        return float4(color, 1.0);
    float2 inside = min(at, 1.0 - at) / fwidth(at);
    // Behind the horizon of a tilted photo there is none.
    float shown = there.z > 0.0 ? saturate(min(inside.x, inside.y) + 0.5) : 0.0;
    return float4(color, 1.0) * shown;
}
