// Develops the sensor data of a camera file with LibRaw, in strips, so that the memory it takes hardly grows with the
// photo.
//
// usage: elea-raw --version
//        elea-raw full|half <file> <out>
//
// <out> becomes a picture in vips' own format with three channels of 16 bits: linear light in the colours of the
// camera, balanced for the white of the shot, as the sensor lies. What it takes to read them goes to standard output as
// JSON: the size, the orientation as EXIF counts it, the value at which each channel is full and what takes a colour
// to linear sRGB. A file that cannot be developed is no failure and answers {"refused": "unsupported" | "damaged" |
// "tooLarge"}.

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <exception>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

#include <libraw/libraw.h>
#include <omp.h>

namespace {

// A strip begins where a tile of LibRaw's demosaicing and the pattern of every sensor do, so that it comes out as it
// would in the whole photo.
constexpr int STEP = 1488;
// Rows at the edge of a strip that lack their neighbours. They are taken from the strip beside it.
constexpr int MARGIN = 32;
// LibRaw takes no fewer rows of X-Trans. When less than that is left for a last strip, the one before it goes to the end.
constexpr int SHORTEST = 512;
// For the sensor data and a strip. With the program itself and what each thread takes, up to 33 MiB, it stays below the
// 768 MiB the caller allows.
constexpr std::uint64_t MEMORY = std::uint64_t{560} * 1024 * 1024;
constexpr int THREADS = 4;

enum class Refusal { Unsupported, Damaged, TooLarge };

struct Picture {
    int width = 0;
    int height = 0;
    int orientation = 1;
    std::array<double, 3> full{};
    std::array<std::array<double, 3>, 3> matrix{};
};

const char *name(Refusal refusal) {
    switch (refusal) {
    case Refusal::Unsupported:
        return "unsupported";
    case Refusal::TooLarge:
        return "tooLarge";
    case Refusal::Damaged:
        break;
    }
    return "damaged";
}

std::optional<Refusal> refusal(int code) {
    switch (code) {
    case LIBRAW_SUCCESS:
        return std::nullopt;
    case LIBRAW_FILE_UNSUPPORTED:
    case LIBRAW_NOT_IMPLEMENTED:
    case LIBRAW_REQUEST_FOR_NONEXISTENT_IMAGE:
        return Refusal::Unsupported;
    case LIBRAW_TOO_BIG:
    case LIBRAW_UNSUFFICIENT_MEMORY:
        return Refusal::TooLarge;
    default:
        return Refusal::Damaged;
    }
}

// Writes a picture in vips' own format from top to bottom.
class Output {
public:
    explicit Output(const char *path) : file(std::fopen(path, "wbx"), &std::fclose) {
        if (!file) {
            throw std::runtime_error("cannot create the picture");
        }
    }

    void begin(int width, int height) {
        // Its magic number, width, height, channels, an unused one, 16 bits without a sign, uncompressed, RGB in 16
        // bits; then the resolution and what vips fills in itself.
        const std::array<std::int32_t, 8> numbers{std::int32_t{0x08f2a6b6}, width, height, 3, 0, 2, 0, 25};
        const std::array<float, 2> resolution{1.0F, 1.0F};
        std::array<char, 64> header{};
        std::memcpy(header.data(), numbers.data(), sizeof numbers);
        std::memcpy(header.data() + sizeof numbers, resolution.data(), sizeof resolution);
        write(header.data(), header.size());
    }

    // Writes the next row, whose pixels are the averages of squares of `side` pixels. At the edge there may be fewer.
    void row(const std::uint16_t (*pixels)[4], int width, int rows, int side, bool is_grey) {
        line.clear();
        for (int left = 0; left < width; left += side) {
            const int columns = std::min(side, width - left);
            const auto count = static_cast<unsigned>(rows * columns);
            for (int channel = 0; channel < 3; ++channel) {
                unsigned sum = count / 2;
                for (int row = 0; row < rows; ++row) {
                    for (int column = left; column < left + columns; ++column) {
                        sum += pixels[static_cast<std::ptrdiff_t>(row) * width + column][is_grey ? 0 : channel];
                    }
                }
                line.push_back(static_cast<std::uint16_t>(sum / count));
            }
        }
        write(line.data(), line.size() * sizeof(std::uint16_t));
    }

    void finish() {
        if (std::fclose(file.release()) != 0) {
            throw std::runtime_error("cannot write the picture");
        }
    }

private:
    void write(const void *data, std::size_t size) {
        if (std::fwrite(data, 1, size, file.get()) != size) {
            throw std::runtime_error("cannot write the picture");
        }
    }

    std::unique_ptr<std::FILE, int (*)(std::FILE *)> file;
    std::vector<std::uint16_t> line;
};

// The camera file. It notices when a decoder needs more than there is: many of LibRaw's take a file that was cut off for
// a complete one and leave the rest of the photo black.
class Source : public LibRaw_bigfile_datastream {
public:
    explicit Source(const char *path) : LibRaw_bigfile_datastream(path) {
        if (valid() == 0) {
            throw std::runtime_error("cannot open the file");
        }
    }

    int read(void *data, std::size_t size, std::size_t count) override {
        if (tell() >= this->size()) {
            ++misses;
        }
        return LibRaw_bigfile_datastream::read(data, size, count);
    }

    int get_char() override {
        const int value = LibRaw_bigfile_datastream::get_char();
        misses += value < 0 ? 1 : 0;
        return value;
    }

    int seek(INT64 offset, int origin) override {
        const int failed = LibRaw_bigfile_datastream::seek(offset, origin);
        if (tell() > size()) {
            misses = LOOKAHEAD + 1;
        }
        return failed;
    }

    void forget() { misses = 0; }
    [[nodiscard]] bool is_cut_off() const { return misses > LOOKAHEAD; }

private:
    // How often a decoder may read ahead at the end of a complete file and find nothing.
    static constexpr int LOOKAHEAD = 8;

    int misses = 0;
};

class Developer : public LibRaw {
public:
    explicit Developer(bool half) : side(half ? 2 : 1) {
        libraw_output_params_t &params = imgdata.params;
        params.user_qual = 3;
        params.output_color = 0;
        // Light beyond the white of the shot is kept; `full` tells where it ends.
        params.highlight = 1;
        // What LibRaw finds out about brightness it finds out in each strip alone. It is done here for the whole photo.
        params.adjust_maximum_thr = 0;
        params.use_auto_wb = 0;
        set_dataerror_handler([](void *damaged, const char *, INT64) { *static_cast<bool *>(damaged) = true; }, &damaged);
    }

    // The picture, or why there is none.
    std::optional<Refusal> develop(Source &file, const char *out, Picture &picture) {
        if (const auto refused = refusal(open_datastream(&file))) {
            return refused;
        }
        if (!is_known()) {
            return Refusal::Unsupported;
        }
        if (needs() > MEMORY) {
            return Refusal::TooLarge;
        }
        file.forget();
        if (const auto refused = refusal(unpack())) {
            return refused;
        }
        if (damaged || file.is_cut_off()) {
            return Refusal::Damaged;
        }
        // LibRaw halves by making a pixel of each cell of a Bayer mosaic. Without one it is done here: on X-Trans, whose
        // cells hold a colour twice or not at all, its threads overwrite each other, and no two runs are the same.
        if (side == 2 && imgdata.idata.filters > LIBRAW_XTRANS && imgdata.rawdata.raw_image != nullptr) {
            imgdata.params.half_size = 1;
            side = 1;
        } else if (side == 2) {
            // One pass on X-Trans instead of three. The difference is gone in the average.
            imgdata.params.user_qual = 2;
        }
        const bool is_grey = imgdata.idata.colors == 1;
        if (is_grey) {
            std::fill_n(imgdata.params.user_mul, 4, 1.0F);
        }
        // Without the white of the shot, daylight. LibRaw would judge it by the picture.
        imgdata.params.use_camera_wb = !is_grey && imgdata.color.cam_mul[0] > 0 ? 1 : 0;
        const int height = imgdata.sizes.height;
        if (const auto refused = find_white(height)) {
            return refused;
        }
        Output output(out);
        const int shrink = imgdata.params.half_size;
        for (int top = 0; top < height; top += STEP) {
            const int end = strip(top, height);
            if (const auto refused = refusal(dcraw_process())) {
                return refused;
            }
            const libraw_image_sizes_t &sizes = imgdata.sizes;
            if (top == 0) {
                describe(picture, end == height ? sizes.height : (height + shrink) >> shrink);
                output.begin(picture.width, picture.height);
            }
            const int first = top == 0 ? 0 : MARGIN >> shrink;
            const int last = sizes.height - (end == height ? 0 : MARGIN >> shrink);
            for (int row = first; row < last; row += side) {
                output.row(imgdata.image + static_cast<std::ptrdiff_t>(row) * sizes.width, sizes.width,
                           std::min(side, last - row), side, is_grey);
            }
            if (end == height) {
                break;
            }
        }
        output.finish();
        return std::nullopt;
    }

private:
    // Three colours, or none, and a way from them to those of a screen.
    [[nodiscard]] bool is_known() {
        const libraw_iparams_t &sensor = imgdata.idata;
        const bool is_grey = sensor.colors == 1;
        const bool has_colors = sensor.colors == 3 && !get_internal_data_pointer()->internal_output_params.raw_color;
        return sensor.is_foveon == 0 && (is_grey || has_colors);
    }

    [[nodiscard]] bool is_mosaic() const { return imgdata.idata.filters != 0 || imgdata.idata.colors == 1; }

    // Sensors that lie askew and pixels that are not square are straightened in the whole photo. All of them are small.
    [[nodiscard]] bool is_plain() {
        return get_internal_data_pointer()->internal_output_params.fuji_width == 0 && imgdata.sizes.pixel_aspect == 1.0;
    }

    // The memory for the sensor data and a strip, in bytes.
    [[nodiscard]] std::uint64_t needs() {
        const libraw_image_sizes_t &sizes = imgdata.sizes;
        const auto area = [](std::uint64_t width, std::uint64_t height) { return width * height; };
        const std::uint64_t each = !is_mosaic() ? 8 : is_phaseone_compressed() ? 4 : 2;
        const int rows = is_plain() ? std::min<int>(sizes.height, STEP + 2 * MARGIN + SHORTEST) : 2 * sizes.height;
        return area(std::max(sizes.raw_width, sizes.width), std::max(sizes.raw_height, sizes.height)) * each +
               area(sizes.width, static_cast<std::uint64_t>(rows)) * 8;
    }

    // Has LibRaw take the strip that begins at `top` next, and returns where it ends.
    int strip(int top, int height) {
        if (!is_plain()) {
            return height;
        }
        const int next = top + STEP;
        const int end = height - next < 2 * MARGIN + SHORTEST ? height : next + 2 * MARGIN;
        const std::array<int, 4> part{0, top, imgdata.rawdata.sizes.width, end - top};
        std::copy(part.begin(), part.end(), imgdata.params.cropbox);
        return end;
    }

    // Many sensors are full somewhat below the value the file or LibRaw's table names. As LibRaw does, the brightest
    // value of the photo counts when it is close to that.
    std::optional<Refusal> find_white(int height) {
        libraw_decoder_info_t decoder{};
        get_decoder_info(&decoder);
        if ((decoder.decoder_flags & LIBRAW_DECODER_FIXEDMAXC) != 0) {
            return std::nullopt;
        }
        unsigned brightest = 0;
        unsigned named = 0;
        for (int top = 0, end = 0; end < height; top += STEP) {
            end = strip(top, height);
            const int subtract = is_mosaic() ? 1 : 0;
            if (const auto refused = refusal(raw2image_ex(subtract))) {
                return refused;
            }
            if (subtract == 0) {
                adjust_bl();
                subtract_black_internal();
            }
            brightest = std::max(brightest, imgdata.color.data_maximum);
            named = imgdata.color.maximum;
        }
        if (brightest < named && brightest > named * LIBRAW_DEFAULT_ADJUST_MAXIMUM_THRESHOLD) {
            imgdata.params.user_sat = static_cast<int>(brightest);
        }
        return std::nullopt;
    }

    void describe(Picture &picture, int height) const {
        picture.width = (imgdata.sizes.width + side - 1) / side;
        picture.height = (height + side - 1) / side;
        // By how LibRaw numbers them.
        constexpr std::array<int, 8> orientations{1, 2, 4, 3, 5, 8, 6, 7};
        picture.orientation = orientations.at(static_cast<std::size_t>(imgdata.sizes.flip & 7));
        const libraw_colordata_t &color = imgdata.color;
        picture.full = {color.pre_mul[0], std::min(color.pre_mul[1], color.pre_mul[3]), color.pre_mul[2]};
        for (std::size_t row = 0; row < 3; ++row) {
            for (std::size_t column = 0; column < 3; ++column) {
                const bool is_grey = imgdata.idata.colors == 1;
                picture.matrix[row][column] = is_grey ? (row == column ? 1 : 0) : color.rgb_cam[row][column];
            }
        }
    }

    int side;
    bool damaged = false;
};

std::string numbers(const std::array<double, 3> &values) {
    std::string text = "[";
    for (const double value : values) {
        if (!std::isfinite(value)) {
            throw std::runtime_error("LibRaw gives colours that are no numbers");
        }
        std::array<char, 32> number{};
        std::snprintf(number.data(), number.size(), "%s%.9g", text.size() > 1 ? "," : "", value);
        text += number.data();
    }
    return text + "]";
}

} // namespace

int main(int count, char **values) {
    const std::vector<std::string_view> args(values + 1, values + count);
    if (args.size() == 1 && args[0] == "--version") {
        std::printf("LibRaw %s\n", LibRaw::version());
        return 0;
    }
    if (args.size() != 3 || (args[0] != "full" && args[0] != "half")) {
        std::fputs("usage: elea-raw --version\n       elea-raw full|half <file> <out>\n", stderr);
        return 2;
    }
    omp_set_num_threads(std::min(omp_get_max_threads(), THREADS));
    try {
        Source source(values[2]);
        // Too large for the stack.
        const auto developer = std::make_unique<Developer>(args[0] == "half");
        Picture picture;
        if (const auto refused = developer->develop(source, values[3], picture)) {
            std::printf("{\"refused\":\"%s\"}\n", name(*refused));
            return 0;
        }
        std::printf("{\"width\":%d,\"height\":%d,\"orientation\":%d,\"full\":%s,\"matrix\":[%s,%s,%s]}\n", picture.width,
                    picture.height, picture.orientation, numbers(picture.full).c_str(), numbers(picture.matrix[0]).c_str(),
                    numbers(picture.matrix[1]).c_str(), numbers(picture.matrix[2]).c_str());
        return 0;
    } catch (const std::bad_alloc &) {
        std::printf("{\"refused\":\"%s\"}\n", name(Refusal::TooLarge));
        return 0;
    } catch (const std::exception &error) {
        std::fprintf(stderr, "elea-raw: %s\n", error.what());
        return 1;
    }
}
