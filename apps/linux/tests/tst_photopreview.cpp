#include "closeup.h"
#include "foundsubject.h"
#include "fullpicture.h"
#include "grainlayer.h"
#include "photopreview.h"
#include "sensorlight.h"
#include "spottool.h"

#include <QColorSpace>
#include <QOffscreenSurface>
#include <QOpenGLContext>
#include <QOpenGLFramebufferObject>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickGraphicsDevice>
#include <QQuickRenderControl>
#include <QQuickRenderTarget>
#include <QQuickWindow>
#include <QRandomGenerator>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <memory>
#include <optional>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;
using elea::bridge::LightSetting;
using elea::bridge::MaskJoining;
using elea::bridge::MaskKind;

namespace {

constexpr int kWidth = 320;
constexpr int kHeight = 200;

struct Amount
{
    LightSetting setting;
    quint8 index;
    qreal value;
};

// One that is where it is put, or stroked across the photo.
struct Masked
{
    MaskKind kind;
    QList<Amount> amounts;
    bool inverted = false;
    qreal low = 0;
    qreal high = 100;
    // Where the colour lies that it is left in, and how different others may be.
    std::optional<QPointF> tint = std::nullopt;
    qreal tolerance = 0;
    // Whether it is left everywhere but in its ranges.
    bool butRange = false;
    bool butTint = false;
    QList<std::pair<MaskKind, MaskJoining>> further = {};
};

// Every hue from dark to bright, beside a dark area with something in it and one without.
rust::Box<elea::bridge::Darkroom> room(bool isWide = false)
{
    rust::Vec<std::uint8_t> pixels;
    pixels.reserve(size_t(kWidth) * kHeight * 4);
    for (int y = 0; y < kHeight; ++y) {
        for (int x = 0; x < kWidth; ++x) {
            QColor color = QColor::fromHsv(x * 359 / kWidth, y % 256, 20 + (x * 7 + y * 3) % 236);
            if (y > 120)
                color = x < kWidth / 2 ? QColor(12, 14, 18) : QColor(8 + x % 24, 10 + y % 16, 12);
            pixels.push_back(std::uint8_t(color.red()));
            pixels.push_back(std::uint8_t(color.green()));
            pixels.push_back(std::uint8_t(color.blue()));
            pixels.push_back(255);
        }
    }
    auto room = elea::bridge::new_darkroom(kWidth, kHeight, std::move(pixels), isWide);
    room->learn_subject(*foundSubject());
    room->learn_subject(*foundSky());
    return room;
}

// Some behind the photo of room(), in a size of its own.
rust::Box<elea::bridge::SensorLight> light()
{
    return sensorLight(kWidth / 2 - 7, kHeight / 2 + 9);
}

void add(elea::bridge::Editor &settings, const Masked &masked)
{
    settings.use_subject(*foundSubject());
    settings.use_subject(*foundSky());
    std::int32_t place = -1;
    if (masked.kind == MaskKind::Brush) {
        const std::uint32_t next = std::uint32_t(settings.masks().size());
        auto stroke = settings.begin_stroke({next, 0}, elea::bridge::MaskJoining::Add, {30, 60, false}, 20, 150, 1);
        stroke->go_to(kWidth / 2.0, 40);
        stroke->go_to(kWidth - 20, 160);
        place = settings.add_stroke(*stroke);
    } else {
        place = settings.add_mask(masked.kind);
    }
    QVERIFY(place >= 0);
    const std::uint32_t index = std::uint32_t(place);
    for (const auto &[kind, joining] : masked.further)
        QVERIFY(settings.add_shape(index, kind, joining) >= 0);
    for (const auto &[setting, part, value] : masked.amounts)
        settings.set_mask_amount(index, setting, value);
    if (masked.inverted)
        settings.invert_mask(index);
    settings.set_mask_range(index, masked.low, masked.high);
    if (masked.tint) {
        const auto pick = settings.pick_mask_colour(*room(), index, masked.tint->x(), masked.tint->y());
        QCOMPARE(pick, elea::bridge::Pick::Done);
        settings.set_mask_tolerance(index, masked.tolerance);
    }
    if (masked.butRange)
        settings.invert_mask_range(index);
    if (masked.butTint)
        settings.invert_mask_colour(index);
}

// Something else in every pixel.
QImage noise(int width, int height)
{
    QImage image(width, height, QImage::Format_RGBX8888);
    QRandomGenerator random(7);
    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            const int light = 60 + x * 100 / width + int(random.bounded(40));
            image.setPixelColor(x, y, QColor(light, light + int(random.bounded(20)), 200 - light / 2));
        }
    }
    return image;
}

rust::Box<elea::bridge::Darkroom> roomOf(const QImage &photo, bool isWide = false)
{
    rust::Vec<std::uint8_t> pixels;
    pixels.reserve(size_t(photo.sizeInBytes()));
    std::copy_n(photo.constBits(), photo.sizeInBytes(), std::back_inserter(pixels));
    return elea::bridge::new_darkroom(quint32(photo.width()), quint32(photo.height()), std::move(pixels), isWide);
}

} // namespace

Q_DECLARE_METATYPE(QList<Amount>)
Q_DECLARE_METATYPE(QList<Masked>)

class TestPhotoPreview : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        QVERIFY(m_context.create());
        m_surface.setFormat(m_context.format());
        m_surface.create();
        QVERIFY(m_context.makeCurrent(&m_surface));
        QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);
        m_window = std::make_unique<QQuickWindow>(&m_control);
        m_window->setGraphicsDevice(QQuickGraphicsDevice::fromOpenGLContext(&m_context));
        m_window->resize(kWidth, kHeight);
        m_window->contentItem()->setSize(QSizeF(kWidth, kHeight));
        QVERIFY(m_control.initialize());
        m_target = std::make_unique<QOpenGLFramebufferObject>(kWidth, kHeight);
        m_window->setRenderTarget(QQuickRenderTarget::fromOpenGLTexture(m_target->texture(), QSize(kWidth, kHeight)));
    }

    void cleanupTestCase()
    {
        m_control.invalidate();
        m_target.reset();
        m_window.reset();
        m_library.reset();
    }

    void theGraphicsCardDrawsWhatTheEngineDoes_data()
    {
        QTest::addColumn<QList<Amount>>("amounts");
        QTest::newRow("neutral") << QList<Amount>{};
        QTest::newRow("light") << QList<Amount>{{LightSetting::Exposure, 0, 0.8}, {LightSetting::Contrast, 0, 40},
                                                {LightSetting::Highlights, 0, -60}, {LightSetting::Shadows, 0, 50}};
        QTest::newRow("dark") << QList<Amount>{{LightSetting::Exposure, 0, 4}};
        QTest::newRow("colour") << QList<Amount>{{LightSetting::Temperature, 0, 40}, {LightSetting::Vibrance, 0, 60},
                                                 {LightSetting::RangeHue, 5, -50}, {LightSetting::ToneHue, 0, 220},
                                                 {LightSetting::ToneSaturation, 0, 40}};
        QTest::newRow("even light") << QList<Amount>{{LightSetting::EvenLight, 0, 100}};
        QTest::newRow("even light and exposure")
            << QList<Amount>{{LightSetting::EvenLight, 0, 70}, {LightSetting::Exposure, 0, 1.2},
                             {LightSetting::Contrast, 0, -20}};
        QTest::newRow("texture") << QList<Amount>{{LightSetting::Texture, 0, 100}};
        QTest::newRow("smoothed") << QList<Amount>{{LightSetting::Texture, 0, -100}};
        QTest::newRow("clarity") << QList<Amount>{{LightSetting::Clarity, 0, 100}};
        QTest::newRow("softened") << QList<Amount>{{LightSetting::Clarity, 0, -100}};
        QTest::newRow("dehazed") << QList<Amount>{{LightSetting::Dehaze, 0, 100}};
        QTest::newRow("hazed") << QList<Amount>{{LightSetting::Dehaze, 0, -100}};
        QTest::newRow("all of it") << QList<Amount>{{LightSetting::Texture, 0, 40}, {LightSetting::Clarity, 0, 60},
                                                    {LightSetting::Dehaze, 0, 50}, {LightSetting::EvenLight, 0, 60},
                                                    {LightSetting::Exposure, 0, 0.6}, {LightSetting::Vibrance, 0, 30}};
    }

    void theGraphicsCardDrawsWhatTheEngineDoes()
    {
        QFETCH(const QList<Amount>, amounts);
        rust::Box<elea::bridge::Editor> settings = elea::bridge::new_editor(kWidth, kHeight);
        for (const auto &[setting, index, value] : amounts)
            settings->set_amount(setting, index, value);
        compareWithTheEngine(*settings);
    }

    void theGraphicsCardDrawsMasksAsTheEngineDoes_data()
    {
        QTest::addColumn<QList<Amount>>("amounts");
        QTest::addColumn<QList<Masked>>("masks");
        QTest::newRow("a gradient") << QList<Amount>{}
                                    << QList<Masked>{{MaskKind::Gradient, {{LightSetting::Exposure, 0, -1.5}}}};
        QTest::newRow("a circle over light")
            << QList<Amount>{{LightSetting::Exposure, 0, 0.8}, {LightSetting::Contrast, 0, 30}}
            << QList<Masked>{{MaskKind::Circle, {{LightSetting::Temperature, 0, 60}, {LightSetting::Shadows, 0, 40}}, true}};
        QTest::newRow("a brush of detail")
            << QList<Amount>{}
            << QList<Masked>{{MaskKind::Brush, {{LightSetting::Clarity, 0, 80}, {LightSetting::Dehaze, 0, 40}}}};
        QTest::newRow("ranges, detail and even light")
            << QList<Amount>{{LightSetting::EvenLight, 0, 60}, {LightSetting::Texture, 0, -50}}
            << QList<Masked>{{MaskKind::Circle, {{LightSetting::Exposure, 0, 1.5}}, false, 0, 40},
                             {MaskKind::Gradient, {{LightSetting::Texture, 0, 90}, {LightSetting::Saturation, 0, -60}},
                              true, 60, 100}};
        QTest::newRow("a colour")
            << QList<Amount>{}
            << QList<Masked>{{MaskKind::Brush, {{LightSetting::Saturation, 0, -80}}, true, 0, 100, QPointF(250, 60), 60}};
        QTest::newRow("colours, brightness and none, on both planes")
            << QList<Amount>{{LightSetting::Clarity, 0, 40}}
            << QList<Masked>{{MaskKind::Circle, {{LightSetting::Exposure, 0, 1}}, true, 0, 100, QPointF(40, 90), 30},
                             {MaskKind::Gradient, {{LightSetting::Tint, 0, 40}}},
                             {MaskKind::Gradient, {{LightSetting::Exposure, 0, -1}}, false, 30, 80, QPointF(160, 60), 100},
                             {MaskKind::Circle, {{LightSetting::Contrast, 0, -40}}, false, 30, 60},
                             {MaskKind::Circle, {{LightSetting::Whites, 0, -50}}, true},
                             {MaskKind::Brush, {{LightSetting::Temperature, 0, 90}}, true, 0, 100, QPointF(280, 100), 80}};
        QTest::newRow("everything but colours and brightness")
            << QList<Amount>{{LightSetting::Clarity, 0, 40}}
            << QList<Masked>{{MaskKind::Circle, {{LightSetting::Exposure, 0, 1}}, true, 0, 100, QPointF(40, 90), 30, false, true},
                             {MaskKind::Gradient, {{LightSetting::Tint, 0, 40}}},
                             {MaskKind::Gradient, {{LightSetting::Exposure, 0, -1}}, false, 30, 80, QPointF(160, 60), 100, true, true},
                             {MaskKind::Circle, {{LightSetting::Contrast, 0, -40}}, false, 30, 60},
                             {MaskKind::Brush, {{LightSetting::Temperature, 0, 90}}, true, 20, 70, QPointF(280, 100), 80, true},
                             {MaskKind::Gradient, {{LightSetting::Whites, 0, -50}}, false, 40, 100, std::nullopt, 0, true}};
        QTest::newRow("the subject") << QList<Amount>{}
                                     << QList<Masked>{{MaskKind::Subject, {{LightSetting::Exposure, 0, 1.5}}}};
        QTest::newRow("a dark and dull background")
            << QList<Amount>{{LightSetting::Contrast, 0, 20}}
            << QList<Masked>{{MaskKind::Background, {{LightSetting::Exposure, 0, -2}, {LightSetting::Saturation, 0, -70}}}};
        QTest::newRow("the subject with others, in ranges and in shapes")
            << QList<Amount>{{LightSetting::EvenLight, 0, 40}}
            << QList<Masked>{{MaskKind::Gradient, {{LightSetting::Exposure, 0, 1}}, false, 0, 100, std::nullopt, 0, false, false,
                              {{MaskKind::Subject, MaskJoining::Within}}},
                             {MaskKind::Subject, {{LightSetting::Saturation, 0, -80}}, true, 0, 100, QPointF(250, 60), 60},
                             {MaskKind::Circle, {{LightSetting::Clarity, 0, 80}}},
                             {MaskKind::Background, {{LightSetting::Tint, 0, 60}}, false, 20, 70},
                             {MaskKind::Subject, {{LightSetting::Temperature, 0, 60}}, false, 0, 100, std::nullopt, 0, false,
                              false, {{MaskKind::Circle, MaskJoining::Subtract}}},
                             {MaskKind::Circle, {{LightSetting::Blacks, 0, 60}}, false, 0, 100, std::nullopt, 0, false, false,
                              {{MaskKind::Background, MaskJoining::Add}}}};
        QTest::newRow("the sky") << QList<Amount>{} << QList<Masked>{{MaskKind::Sky, {{LightSetting::Exposure, 0, -1.5}}}};
        QTest::newRow("the sky before the subject")
            << QList<Amount>{}
            << QList<Masked>{{MaskKind::Sky, {{LightSetting::Temperature, 0, -60}}},
                             {MaskKind::Subject, {{LightSetting::Exposure, 0, 1.5}}}};
        QTest::newRow("the subject and the sky with others, in ranges, in shapes and on both planes")
            << QList<Amount>{{LightSetting::Contrast, 0, 20}}
            << QList<Masked>{{MaskKind::Circle, {{LightSetting::Clarity, 0, 80}}},
                             {MaskKind::Background, {{LightSetting::Exposure, 0, -1}}},
                             {MaskKind::AroundSky, {{LightSetting::Saturation, 0, -70}}, false, 20, 70},
                             {MaskKind::Gradient, {{LightSetting::Exposure, 0, 1}}, false, 0, 100, std::nullopt, 0, false, false,
                              {{MaskKind::Sky, MaskJoining::Within}}},
                             {MaskKind::Sky, {{LightSetting::Tint, 0, 60}}, true, 0, 100, QPointF(250, 60), 60},
                             {MaskKind::Subject, {{LightSetting::Temperature, 0, 60}}, false, 0, 100, std::nullopt, 0, false,
                              false, {{MaskKind::Circle, MaskJoining::Subtract}}},
                             {MaskKind::Circle, {{LightSetting::Blacks, 0, 60}}, false, 0, 100, std::nullopt, 0, false, false,
                              {{MaskKind::AroundSky, MaskJoining::Add}}}};
        QTest::newRow("as many as there may be")
            << QList<Amount>{{LightSetting::Exposure, 0, 0.4}}
            << QList<Masked>{{MaskKind::Gradient, {{LightSetting::Exposure, 0, -2}}},
                             {MaskKind::Circle, {{LightSetting::Tint, 0, 50}}},
                             {MaskKind::Brush, {{LightSetting::Blacks, 0, 40}}},
                             {MaskKind::Circle, {{LightSetting::Vibrance, 0, 70}}, true},
                             {MaskKind::Gradient, {{LightSetting::Clarity, 0, 70}}, true},
                             {MaskKind::Circle, {{LightSetting::Contrast, 0, 60}}, false, 30, 60},
                             {MaskKind::Brush, {{LightSetting::Dehaze, 0, -40}}, true},
                             {MaskKind::Circle, {{LightSetting::Whites, 0, -50}}}};
    }

    void theGraphicsCardDrawsMasksAsTheEngineDoes()
    {
        QFETCH(const QList<Amount>, amounts);
        QFETCH(const QList<Masked>, masks);
        rust::Box<elea::bridge::Editor> settings = elea::bridge::new_editor(kWidth, kHeight);
        for (const auto &[setting, index, value] : amounts)
            settings->set_amount(setting, index, value);
        for (const Masked &masked : masks) {
            add(*settings, masked);
            QVERIFY(!QTest::currentTestFailed());
        }
        compareWithTheEngine(*settings);
    }

    void theGraphicsCardDrawsTheLightBehindAPhotoAsTheEngineDoes_data()
    {
        QTest::addColumn<QList<Amount>>("amounts");
        QTest::addColumn<QList<Masked>>("masks");
        const QList<Amount> cold{{LightSetting::Temperature, 0, -80}, {LightSetting::Contrast, 0, 20}};
        const QList<Amount> dark{{LightSetting::Exposure, 0, -1.5}};
        QTest::newRow("nothing of it") << QList<Amount>{{LightSetting::Exposure, 0, 0.8}} << QList<Masked>{};
        QTest::newRow("colder") << cold << QList<Masked>{};
        QTest::newRow("warmer and brighter")
            << QList<Amount>{{LightSetting::Temperature, 0, 60}, {LightSetting::Tint, 0, -20}, {LightSetting::Exposure, 0, 1}}
            << QList<Masked>{};
        QTest::newRow("darker") << dark << QList<Masked>{};
        QTest::newRow("darker and all of it")
            << QList<Amount>{{LightSetting::Exposure, 0, -1}, {LightSetting::EvenLight, 0, 60}, {LightSetting::Clarity, 0, 40},
                             {LightSetting::Dehaze, 0, 40}, {LightSetting::Vibrance, 0, 30}}
            << QList<Masked>{};
        QTest::newRow("in a mask alone")
            << QList<Amount>{{LightSetting::Contrast, 0, 10}}
            << QList<Masked>{{MaskKind::Gradient, {{LightSetting::Shadows, 0, 40}}},
                             {MaskKind::Circle, {{LightSetting::Temperature, 0, 70}}, true}};
        QTest::newRow("in the subject alone")
            << cold << QList<Masked>{{MaskKind::Subject, {{LightSetting::Temperature, 0, 80}}}};
        QTest::newRow("in the sky, with a subject in another light")
            << cold << QList<Masked>{{MaskKind::Subject, {{LightSetting::Exposure, 0, 1}}},
                                     {MaskKind::Sky, {{LightSetting::Temperature, 0, 80}}}};
        QTest::newRow("in all but a mask")
            << cold << QList<Masked>{{MaskKind::Circle, {{LightSetting::Temperature, 0, 80}}, true},
                                     {MaskKind::Gradient, {{LightSetting::Clarity, 0, 60}}}};
        QTest::newRow("in a mask that is darker where the photo is brighter")
            << QList<Amount>{{LightSetting::Exposure, 0, 1}}
            << QList<Masked>{{MaskKind::Circle, {{LightSetting::Exposure, 0, -2.5}}, true}};
        QTest::newRow("in as many masks as there may be")
            << dark << QList<Masked>{{MaskKind::Gradient, {{LightSetting::Exposure, 0, -1}}},
                                     {MaskKind::Circle, {{LightSetting::Tint, 0, 50}}},
                                     {MaskKind::Brush, {{LightSetting::Blacks, 0, 40}}},
                                     {MaskKind::Circle, {{LightSetting::Exposure, 0, 1.5}}, true},
                                     {MaskKind::Gradient, {{LightSetting::Clarity, 0, 70}}, true},
                                     {MaskKind::Circle, {{LightSetting::Temperature, 0, 60}}, false, 30, 60},
                                     {MaskKind::Brush, {{LightSetting::Dehaze, 0, -40}}, true},
                                     {MaskKind::Circle, {{LightSetting::Temperature, 0, -50}}}};
    }

    void theGraphicsCardDrawsTheLightBehindAPhotoAsTheEngineDoes()
    {
        QFETCH(const QList<Amount>, amounts);
        QFETCH(const QList<Masked>, masks);
        rust::Box<elea::bridge::Editor> settings = elea::bridge::new_editor(kWidth, kHeight);
        settings->start_from_light();
        for (const auto &[setting, index, value] : amounts)
            settings->set_amount(setting, index, value);
        for (const Masked &masked : masks) {
            add(*settings, masked);
            QVERIFY(!QTest::currentTestFailed());
        }
        QVERIFY(room()->lit(*light())->has_light());
        compareWithTheEngine(*settings, true);
    }

    void theLightBehindAPhotoFollowsASlider()
    {
        PhotoEditor editor;
        PhotoPreview preview;
        preview.setSize(QSizeF(kWidth, kHeight));
        preview.setEditor(&editor);
        preview.setParentItem(m_window->contentItem());
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        const auto lit = room()->lit(*light());
        editor.setResult({elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(kWidth, kHeight), lit->lit_as(*lit)});
        editor.change([](elea::bridge::Editor &settings) { settings.start_from_light(); });
        const Darkroom *darkroom = editor.darkroom();
        const auto isLit = [&] { return darkroom->photo() && !darkroom->photo()->codes.isNull(); };
        QTRY_VERIFY(isLit());
        const auto compareWith = [&](const rust::Box<elea::bridge::Darkroom> &room) {
            Darkroom engine;
            engine.setDrawing(true);
            engine.open(m_library.get(), room->lit_as(*room), editor.settings().light());
            QTRY_VERIFY(engine.photo());
            QTRY_VERIFY(matches(rendered(), engine.photo()->drawn));
        };
        compareWith(lit);
        const QImage tables = darkroom->photo()->tables;
        for (const qreal temperature : {30.0, -60.0, 0.0}) {
            editor.change([&](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Temperature, 0, temperature); });
            QTRY_COMPARE(darkroom->photo()->relights.isNull(), temperature == 0);
            compareWith(lit);
            QVERIFY(!QTest::currentTestFailed());
            // Only what changes is made and brought again.
            QCOMPARE(darkroom->photo()->tables.constBits(), tables.constBits());
        }
        // Without the light, as close to it as the picture comes.
        editor.change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Temperature, 0, 50); });
        editor.setLight({elea::bridge::LightState::Refused, noLight()});
        QTRY_VERIFY(!isLit());
        QVERIFY(darkroom->photo()->relights.isNull());
        compareWith(room());
    }

    void aPhotoLiesAsTheEngineLaysIt_data()
    {
        QTest::addColumn<int>("quarters");
        QTest::addColumn<bool>("mirrored");
        QTest::addColumn<qreal>("straighten");
        QTest::addColumn<qreal>("vertical");
        QTest::addColumn<qreal>("horizontal");
        QTest::newRow("straight") << 0 << false << 0.0 << 0.0 << 0.0;
        QTest::newRow("turned and mirrored") << 1 << true << 7.5 << 0.0 << 0.0;
        QTest::newRow("in perspective") << 0 << false << 0.0 << 80.0 << -45.0;
        QTest::newRow("all of it") << 3 << true << -4.0 << -60.0 << 70.0;
    }

    void aPhotoLiesAsTheEngineLaysIt()
    {
        QFETCH(const int, quarters);
        QFETCH(const bool, mirrored);
        QFETCH(const qreal, straighten);
        QFETCH(const qreal, vertical);
        QFETCH(const qreal, horizontal);
        constexpr int side = 200;
        // Even, so the filters make no difference, and another colour everywhere.
        rust::Vec<std::uint8_t> pixels;
        for (int y = 0; y < side; ++y) {
            for (int x = 0; x < side; ++x) {
                for (const int channel : {x, y, side - x, 255})
                    pixels.push_back(std::uint8_t(channel));
            }
        }
        PhotoEditor editor;
        QQmlEngine qml;
        QQmlComponent component(&qml, "Elea", "EditedPhoto");
        const std::unique_ptr<QQuickItem> item(qobject_cast<QQuickItem *>(component.createWithInitialProperties(
            {{u"editor"_s, QVariant::fromValue(&editor)}, {u"scaling"_s, 1.0}})));
        QVERIFY2(item, qPrintable(component.errorString()));
        item->setParentItem(m_window->contentItem());
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        editor.setResult({elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(side, side),
                          elea::bridge::new_darkroom(side, side, std::move(pixels), false)});
        QTRY_VERIFY(item->property("ready").toBool());
        editor.change([&](elea::bridge::Editor &settings) {
            settings.turn(quint8(quarters));
            if (mirrored)
                settings.mirror();
            settings.straighten(straighten);
            settings.set_amount(LightSetting::TiltVertical, 0, vertical);
            settings.set_amount(LightSetting::TiltHorizontal, 0, horizontal);
        });
        item->setSize(editor.crop().size());

        const QSize shown = editor.pixels();
        const QImage photo = editor.darkroom()->photo()->photo;
        const auto finish = editor.settings().finish();
        const auto grain = finish->grain(quint32(shown.width()), quint32(shown.height()));
        const QImage expected = toQImage(finish->draw({photo.constBits(), size_t(photo.sizeInBytes())}, side, side, *grain));
        QCOMPARE(expected.size(), shown);
        // Without what lies on the edge.
        const QRect inside = QRect(QPoint(), shown).adjusted(1, 1, -1, -1);
        const int most = apart(rendered().copy(inside), expected.copy(inside));
        QVERIFY2(most <= 3, qPrintable(u"%1 steps apart"_s.arg(most)));
    }

    void theGraphicsCardLaysTheGrainOfTheEngine()
    {
        PhotoEditor editor;
        QQmlEngine qml;
        QQmlComponent component(&qml, "Elea", "EditedPhoto");
        const std::unique_ptr<QQuickItem> item(qobject_cast<QQuickItem *>(component.createWithInitialProperties(
            {{u"editor"_s, QVariant::fromValue(&editor)}, {u"scaling"_s, 1.0}})));
        QVERIFY2(item, qPrintable(component.errorString()));
        item->setSize(QSizeF(kWidth, kHeight));
        item->setParentItem(m_window->contentItem());
        const auto *layer = item->findChild<GrainLayer *>(u"grain"_s);
        QVERIFY(layer);
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        editor.setResult({elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(kWidth, kHeight), room()});
        QTRY_VERIFY(item->property("ready").toBool());
        QVERIFY(!layer->isShading());
        const auto drawn = [&](const QImage &photo) {
            const auto finish = editor.settings().finish();
            const auto grain = finish->grain(kWidth, kHeight);
            return toQImage(finish->draw({photo.constBits(), size_t(photo.sizeInBytes())}, kWidth, kHeight, *grain));
        };
        const QImage plain = editor.darkroom()->photo()->photo;

        editor.change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Grain, 0, 100); });
        QTRY_VERIFY(layer->isShading());
        const QImage strong = drawn(plain);
        QVERIFY(strong != plain);
        compare(rendered(), strong);

        // Only the strength is another one.
        editor.change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Grain, 0, 35); });
        compare(rendered(), drawn(plain));

        QVERIFY(item->setProperty("whole", true));
        QVERIFY(!layer->isShading());
        compare(rendered(), plain);
        QVERIFY(item->setProperty("whole", false));
        QVERIFY(layer->isShading());
        editor.change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::GrainSize, 0, 90); });
        QTRY_VERIFY(rendered() != strong && matches(rendered(), drawn(plain)));
    }

    void aPhotoThatEndsWithinAPixelHasAllOfTheGrain()
    {
        // As wide as in a window, where the photo rarely ends with a pixel.
        constexpr QSizeF size(299.6, 187.3);
        constexpr QSize whole(300, 187);
        PhotoEditor editor;
        QQmlEngine qml;
        QQmlComponent component(&qml, "Elea", "EditedPhoto");
        const std::unique_ptr<QQuickItem> item(qobject_cast<QQuickItem *>(component.createWithInitialProperties(
            {{u"editor"_s, QVariant::fromValue(&editor)}, {u"scaling"_s, size.width() / kWidth}})));
        QVERIFY2(item, qPrintable(component.errorString()));
        item->setSize(size);
        item->setParentItem(m_window->contentItem());
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        editor.setResult({elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(kWidth, kHeight), room()});
        QTRY_VERIFY(item->property("ready").toBool());
        // Without what lies on the edge.
        const QRect inside(0, 0, whole.width() - 1, whole.height() - 1);
        const QImage plain = rendered().copy(QRect(QPoint(), whole));

        editor.change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Grain, 0, 100); });
        QTRY_VERIFY(item->findChild<GrainLayer *>(u"grain"_s)->isShading());
        const auto finish = editor.settings().finish();
        const auto grain = finish->grain(quint32(whole.width()), quint32(whole.height()));
        const QImage expected =
            toQImage(finish->draw({plain.constBits(), size_t(plain.sizeInBytes())}, quint32(whole.width()),
                                  quint32(whole.height()), *grain));
        compare(rendered().copy(inside), expected.copy(inside));
    }

    void spotsStayWithoutLightAndColour()
    {
        PhotoEditor editor;
        QQmlEngine qml;
        QQmlComponent component(&qml, "Elea", "EditedPhoto");
        const std::unique_ptr<QQuickItem> item(qobject_cast<QQuickItem *>(component.createWithInitialProperties(
            {{u"editor"_s, QVariant::fromValue(&editor)}, {u"scaling"_s, 1.0}})));
        QVERIFY2(item, qPrintable(component.errorString()));
        item->setSize(QSizeF(kWidth, kHeight));
        item->setParentItem(m_window->contentItem());
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        editor.setResult({elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(kWidth, kHeight), room()});
        QTRY_VERIFY(item->property("ready").toBool());
        const QImage plain = editor.darkroom()->photo()->photo;

        SpotTool tool;
        tool.setEditor(&editor);
        tool.setScaling(1);
        tool.setActive(true);
        QVERIFY(tool.press({160, 60}));
        tool.release(true);
        QTRY_COMPARE(tool.marks().size(), 1);
        editor.change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Exposure, 0, 1); });
        QTRY_COMPARE(editor.darkroom()->photo()->exposure, 1.0f);
        const QImage retouched = editor.darkroom()->photo()->photo;
        QVERIFY(retouched != plain);
        const QImage bright = rendered();
        QVERIFY(!matches(bright, retouched));

        QVERIFY(item->setProperty("uncoloured", true));
        compare(rendered(), retouched);
        QVERIFY(item->setProperty("uncoloured", false));
        compare(rendered(), bright);

        // What is done about noise goes with light and colour.
        const auto denoise = [&](double noise) {
            editor.change([noise](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Noise, 0, noise); });
        };
        denoise(80);
        QTRY_VERIFY(editor.darkroom()->photo()->photo != retouched);
        QCOMPARE(editor.darkroom()->photo()->healed, retouched);
        QVERIFY(rendered() != bright);
        QVERIFY(item->setProperty("uncoloured", true));
        compare(rendered(), retouched);
        QVERIFY(item->setProperty("uncoloured", false));
        denoise(0);
        QTRY_COMPARE(editor.darkroom()->photo()->photo, retouched);
        compare(rendered(), bright);

        // The other way round.
        editor.setUnretouched(true);
        QTRY_COMPARE(editor.darkroom()->photo()->photo, plain);
        QVERIFY(rendered() != bright);
        QCOMPARE(tool.marks().size(), 1);
        editor.setUnretouched(false);
        QTRY_COMPARE(editor.darkroom()->photo()->photo, retouched);
        compare(rendered(), bright);
    }

    void theMagnifierShowsThePixelsOfThePhoto()
    {
        constexpr QSize size(1200, 800);
        const QImage file = noise(size.width(), size.height());
        PhotoEditor editor;
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        QQmlEngine qml;
        PhotoLibrary::setInstance(m_library.get());
        QQmlComponent component(&qml, "Elea", "Magnifier");
        constexpr qreal scaling = 0.25;
        const std::unique_ptr<QQuickItem> item(qobject_cast<QQuickItem *>(component.createWithInitialProperties(
            {{u"editor"_s, QVariant::fromValue(&editor)}, {u"scaling"_s, scaling}, {u"corner"_s, QPointF(10, 0)},
             {u"active"_s, true}, {u"held"_s, true}, {u"reducedMotion"_s, true}})));
        QVERIFY2(item, qPrintable(component.errorString()));
        item->setSize(QSizeF(kWidth, kHeight));
        item->setParentItem(m_window->contentItem());
        auto *picture = item->findChild<FullPicture *>();
        auto *close = item->findChild<CloseUp *>(u"closeUp"_s);
        auto *glass = item->findChild<QQuickItem *>(u"magnifier"_s);
        QVERIFY(picture && close && glass);
        editor.setResult({elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(1200, 800),
                          roomOf(file.scaled(300, 200, Qt::KeepAspectRatio, Qt::SmoothTransformation)
                                     .convertToFormat(QImage::Format_RGBX8888))});
        QTRY_VERIFY(!close->shown().isEmpty());
        QVERIFY(!close->isReady());
        picture->setImage(file);
        QTRY_VERIFY(close->isReady());

        const auto seen = [&] { return QRectF(glass->position(), glass->size()).toRect(); };
        // What it shows of the photo as that lies.
        const auto expected = [&](const QImage &photo) {
            const QRectF sight = item->property("sight").toRectF();
            return photo.copy(sight.toRect());
        };
        QVERIFY(seen().width() > 80 && item->contains(seen().topLeft()) && item->contains(seen().bottomRight()));
        compare(rendered().copy(seen()), expected(file));

        close->put({100, 700});
        QTRY_VERIFY(close->part().contains(100, 700));
        compare(rendered().copy(seen()), expected(file));
        // As far as it goes, and still full.
        close->put({-50, 5000});
        QTRY_COMPARE(close->part().bottomLeft(), QPoint(0, 799));
        compare(rendered().copy(seen()), expected(file));
        close->move(1, -1);
        QTRY_VERIFY(close->part().left() > 0 && close->part().bottom() < 799);
        compare(rendered().copy(seen()), expected(file));

        const QImage before = close->image();
        const auto preview = editor.darkroom()->photo();
        editor.change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Noise, 0, 100); });
        QTRY_VERIFY(close->image() != before);
        // Which only follows once it rests.
        QCOMPARE(editor.darkroom()->photo(), preview);
        QVERIFY(!matches(rendered().copy(seen()), expected(file)));
        QTRY_VERIFY(editor.darkroom()->photo()->photo != preview->photo);
        QVERIFY(item->setProperty("before", true));
        QTRY_COMPARE(close->image(), before);
        compare(rendered().copy(seen()), expected(file));
        QVERIFY(item->setProperty("before", false));
        QTRY_VERIFY(close->image() != before);

        editor.change([](elea::bridge::Editor &settings) {
            settings.set_amount(LightSetting::Noise, 0, 0);
            settings.turn(1);
            settings.mirror();
        });
        QVERIFY(item->setProperty("scaling", 0.2));
        QTRY_VERIFY(matches(rendered().copy(seen()),
                            expected(file.transformed(QTransform().rotate(90)).flipped(Qt::Horizontal))));

        // In the light of the photo.
        const auto light = [&] { return qGray(rendered().copy(seen()).pixel(40, 40)); };
        const int dark = light();
        editor.change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Exposure, 0, 2); });
        QTRY_VERIFY(light() > dark + 60);
    }

    void theMagnifierShowsAPhotoInDisplayP3AsTheEditorDoes()
    {
        QImage file(600, 400, QImage::Format_RGBX8888);
        file.fill(QColor(250, 90, 20));
        PhotoEditor editor;
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        FullPicture picture;
        CloseUp close;
        close.setParentItem(m_window->contentItem());
        close.setEditor(&editor);
        close.setPicture(&picture);
        close.setSide(100);
        editor.setResult({elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(600, 400),
                          roomOf(file.scaled(300, 200), true)});
        QTRY_VERIFY(!close.shown().isEmpty());
        QVERIFY(editor.isWide());
        // In sRGB it cannot be drawn from here.
        picture.setImage(file);
        QTest::qWait(50);
        QVERIFY(!close.isReady());
        file.setColorSpace(QColorSpace::DisplayP3);
        picture.setImage(file);
        QTRY_VERIFY(close.isReady());

        const auto near = [&close](const QImage &shown) {
            const QColor one = close.image().pixelColor(5, 5);
            const QColor other = shown.pixelColor(5, 5);
            return qAbs(one.red() - other.red()) < 3 && qAbs(one.green() - other.green()) < 3
                && qAbs(one.blue() - other.blue()) < 3;
        };
        const QImage before = editor.darkroom()->photo()->healed;
        QVERIFY(before.pixelColor(5, 5) != QColor(250, 90, 20));
        QVERIFY(near(before));
        close.setPlain(true);
        QTRY_COMPARE(close.image().pixelColor(5, 5), before.pixelColor(5, 5));
        close.setPlain(false);
        editor.darkroom()->setDrawing(true);
        editor.change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Exposure, 0, -1); });
        QTRY_VERIFY(!editor.darkroom()->photo()->drawn.isNull() && near(editor.darkroom()->photo()->drawn));
        QVERIFY(!near(before));
    }

    void anotherPictureOfThePhotoTakesItsPlaceWithItsSettings()
    {
        rust::Box<elea::bridge::Editor> settings = elea::bridge::new_editor(kWidth, kHeight);
        settings->set_amount(LightSetting::Clarity, 0, 40);
        settings->set_amount(LightSetting::EvenLight, 0, 40);
        settings->set_amount(LightSetting::Sharpness, 0, 60);
        Darkroom expected;
        expected.open(m_library.get(), room(true), settings->light());
        Darkroom darkroom;
        QSignalSpy developed(&darkroom, &Darkroom::developed);
        // Of no photo there is no other picture.
        darkroom.exchange(room(true));
        darkroom.open(m_library.get(), room(), settings->light());
        QTRY_VERIFY(darkroom.photo() && expected.photo());
        const auto narrow = darkroom.photo();
        darkroom.exchange(room(true));
        QCOMPARE(darkroom.photo(), narrow);
        QTRY_VERIFY(darkroom.photo() != narrow);
        const auto photo = darkroom.photo();
        QVERIFY(photo->isWide && !narrow->isWide);
        // At once as fine as it was, and with maps of its own.
        QCOMPARE(photo->tableSize, narrow->tableSize);
        QCOMPARE(photo->photo, expected.photo()->photo);
        QCOMPARE(photo->tables, expected.photo()->tables);
        QCOMPARE(photo->lightMap, expected.photo()->lightMap);
        QCOMPARE(photo->areas, expected.photo()->areas);
        QCOMPARE(developed.size(), 2);

        darkroom.exchange(room());
        darkroom.close();
        QTest::qWait(300);
        QVERIFY(!darkroom.photo() && !darkroom.room());
    }

    void aPhotoOfAnotherSizeIsNotShownCloseUp()
    {
        PhotoEditor editor;
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        FullPicture picture;
        CloseUp close;
        close.setParentItem(m_window->contentItem());
        close.setEditor(&editor);
        close.setPicture(&picture);
        close.setSide(100);
        editor.setResult({elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(600, 400),
                          roomOf(noise(300, 200))});
        QTRY_VERIFY(!close.shown().isEmpty());
        QVERIFY(!close.isForeign());
        picture.setImage(noise(600, 399));
        QVERIFY(close.isForeign());
        QTest::qWait(50);
        QVERIFY(!close.isReady());
        picture.setImage(noise(600, 400));
        QVERIFY(!close.isForeign());
        QTRY_VERIFY(close.isReady());

        // Of another photo there is nothing until it came.
        editor.setResult({elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(500, 400),
                          roomOf(noise(250, 200))});
        QVERIFY(!close.isReady() && close.isForeign());
    }

    void changesAreCoarseUntilTheyRest()
    {
        rust::Box<elea::bridge::Editor> settings = elea::bridge::new_editor(kWidth, kHeight);
        Darkroom darkroom;
        QSignalSpy developed(&darkroom, &Darkroom::developed);
        darkroom.open(m_library.get(), room(), settings->light());
        QTRY_COMPARE(developed.size(), 1);
        const int fine = darkroom.photo()->tableSize;
        darkroom.setLight(settings->light());
        for (int step = 1; step <= 50; ++step) {
            settings->set_amount(LightSetting::EvenLight, 0, step);
            darkroom.setLight(settings->light());
        }
        QTRY_VERIFY(darkroom.photo()->tableSize < fine);
        QTRY_COMPARE(darkroom.photo()->tableSize, fine);
        // The first, the last and that finely; all others were skipped.
        QCOMPARE(developed.size(), 4);
        QCOMPARE(darkroom.photo()->evenLight, 0.5f);
        QVERIFY(!darkroom.photo()->lightMap.isNull());
        QVERIFY(darkroom.photo()->areas.isNull() && darkroom.photo()->fine.isNull());

        settings->set_amount(LightSetting::Clarity, 0, 20);
        darkroom.setLight(settings->light());
        QTRY_VERIFY(!darkroom.photo()->areas.isNull());
        const qint64 known = darkroom.photo()->areas.cacheKey();
        settings->set_amount(LightSetting::Clarity, 0, 0);
        settings->set_amount(LightSetting::Texture, 0, 50);
        darkroom.setLight(settings->light());
        QTRY_COMPARE(darkroom.photo()->detail[0], 0.5f);
        QCOMPARE(darkroom.photo()->detail[1], 0.0f);
        QCOMPARE(darkroom.photo()->areas.cacheKey(), known);
        QTRY_COMPARE(darkroom.photo()->tableSize, fine);

        settings->set_amount(LightSetting::Exposure, 0, 1);
        darkroom.setLight(settings->light());
        darkroom.close();
        QVERIFY(!darkroom.photo());
        const qsizetype before = developed.size();
        QTest::qWait(400);
        QCOMPARE(developed.size(), before);
    }

    void theAreasOfMasksStayWhileTheirSlidersMove()
    {
        rust::Box<elea::bridge::Editor> settings = elea::bridge::new_editor(kWidth, kHeight);
        Darkroom darkroom;
        darkroom.open(m_library.get(), room(), settings->light());
        QTRY_VERIFY(darkroom.photo());
        QVERIFY(darkroom.photo()->coverage.isNull() && darkroom.photo()->maskRanges.empty());
        const auto shows = [&darkroom](size_t masks, float exposure) {
            const auto photo = darkroom.photo();
            return photo->maskRanges.size() == 2 * masks && (masks == 0 || photo->maskAmounts[3] == exposure);
        };

        QCOMPARE(settings->add_mask(MaskKind::Circle), 0);
        settings->set_mask_amount(0, LightSetting::Exposure, 1);
        darkroom.setLight(settings->light());
        QTRY_VERIFY(shows(1, 1));
        const qint64 known = darkroom.photo()->coverage.cacheKey();
        QVERIFY(darkroom.photo()->brightness.isNull());
        settings->set_mask_amount(0, LightSetting::Exposure, 2);
        settings->set_mask_range(0, 20, 100);
        darkroom.setLight(settings->light());
        QTRY_VERIFY(shows(1, 2));
        QCOMPARE(darkroom.photo()->coverage.cacheKey(), known);
        QCOMPARE(darkroom.photo()->maskRanges.front(), 0.2f);
        QVERIFY(!darkroom.photo()->brightness.isNull());

        settings->drag_mask({0, 0}, elea::bridge::MaskGrip::Whole, 40, 40);
        darkroom.setLight(settings->light());
        QTRY_VERIFY(darkroom.photo()->coverage.cacheKey() != known);
        settings->remove_mask(0);
        darkroom.setLight(settings->light());
        QTRY_VERIFY(shows(0, 0));
        QVERIFY(darkroom.photo()->coverage.isNull());
    }

    void theSubjectStaysWhileSlidersMoveAndFollowsTheRetouching()
    {
        PhotoEditor editor;
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        editor.setResult({elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(kWidth, kHeight), room()});
        const auto photo = [&editor] { return editor.darkroom()->photo(); };
        editor.change([](elea::bridge::Editor &settings) {
            add(settings, {MaskKind::Subject, {{LightSetting::Exposure, 0, 1}}});
        });
        QVERIFY(!QTest::currentTestFailed());
        QTRY_VERIFY(photo() && !photo()->subjects.isNull());
        const QImage subject = photo()->subjects;
        // Without anything of the subject, and below with all of it.
        QCOMPARE(photo()->coverage.height() % 2, 0);

        editor.change([](elea::bridge::Editor &settings) { settings.set_mask_amount(0, LightSetting::Exposure, 2); });
        QTRY_COMPARE(photo()->maskAmounts[3], 2.0f);
        QCOMPARE(photo()->subjects.cacheKey(), subject.cacheKey());

        // What is hidden no longer tells the subject from what is around it.
        SpotTool tool;
        tool.setEditor(&editor);
        tool.setScaling(1);
        tool.setActive(true);
        QVERIFY(tool.press({110, 60}));
        tool.release(true);
        QTRY_COMPARE(tool.marks().size(), 1);
        QTRY_VERIFY(photo()->subjects != subject);
        while (!tool.marks().isEmpty())
            editor.undo();
        QTRY_COMPARE(photo()->subjects, subject);

        // Another room of the photo, which nobody told of the subject.
        editor.darkroom()->exchange(roomOf(photo()->photo.copy(), true));
        QTRY_VERIFY(photo()->isWide);
        QVERIFY(!photo()->subjects.isNull());

        // The sky comes below it, until the first map is that of the sky.
        editor.change([](elea::bridge::Editor &settings) { add(settings, {MaskKind::Sky, {{LightSetting::Exposure, 0, 1}}}); });
        QVERIFY(!QTest::currentTestFailed());
        QTRY_COMPARE(photo()->subjectCount, 2);
        QCOMPARE(photo()->subjects.height(), 2 * subject.height());
        QCOMPARE(photo()->maskSubjects, (std::vector{0.0f, 1.0f}));
        editor.change([](elea::bridge::Editor &settings) { settings.remove_mask(0); });
        QTRY_COMPARE(photo()->subjectCount, 1);
        QCOMPARE(photo()->subjects.height(), subject.height());
        QCOMPARE(photo()->maskSubjects, std::vector{0.0f});

        editor.change([](elea::bridge::Editor &settings) { settings.remove_mask(0); });
        QTRY_VERIFY(photo()->maskRanges.empty());
        QVERIFY(photo()->subjects.isNull());
    }

    void detailIsExpectedWithAndWithoutAPhoto()
    {
        rust::Box<elea::bridge::Editor> settings = elea::bridge::new_editor(kWidth, kHeight);
        Darkroom darkroom;
        darkroom.expectDetail();
        QVERIFY(!darkroom.photo());
        darkroom.open(m_library.get(), room(), settings->light());
        // Its map may be made still.
        darkroom.close();
        darkroom.open(m_library.get(), room(), settings->light());
        darkroom.expectDetail();
        settings->set_amount(LightSetting::Dehaze, 0, 50);
        darkroom.setLight(settings->light());
        QTRY_VERIFY(darkroom.photo() && darkroom.photo()->detail[2] == 0.5f);
        QVERIFY(!darkroom.photo()->areas.isNull() && !darkroom.photo()->fine.isNull());
    }

private:
    void compareWithTheEngine(const elea::bridge::Editor &settings, bool isLit = false)
    {
        QImage narrow;
        for (const bool isWide : {false, true}) {
            compareWithTheEngine(settings, isWide, isLit, narrow);
            if (QTest::currentTestFailed())
                QFAIL(isWide ? "in Display P3" : "in sRGB");
        }
    }

    // `other` is what was drawn last, of the same numbers in the other space.
    void compareWithTheEngine(const elea::bridge::Editor &settings, bool isWide, bool isLit, QImage &other)
    {
        const auto room = [&] { return isLit ? ::room(isWide)->lit(*light()) : ::room(isWide); };
        // The engine alone.
        Darkroom engine;
        engine.setDrawing(true);
        engine.open(m_library.get(), room(), settings.light());
        QTRY_VERIFY(engine.photo());
        QVERIFY(engine.photo()->drawn != other);
        other = engine.photo()->drawn;

        PhotoEditor editor;
        PhotoPreview preview;
        preview.setSize(QSizeF(kWidth, kHeight));
        preview.setEditor(&editor);
        preview.setParentItem(m_window->contentItem());
        QVERIFY(!preview.isReady());
        editor.darkroom()->open(m_library.get(), room(), settings.light());
        QTRY_VERIFY(preview.isReady());
        QVERIFY(editor.darkroom()->photo()->drawn.isNull());
        QCOMPARE(preview.pixels(), QSize(kWidth, kHeight));
        const QImage actual = rendered();
        const QImage expected = engine.photo()->drawn;
        QCOMPARE(actual.size(), expected.size());
        if (!isWide) {
            compare(actual, expected);
            return;
        }
        // The engine has whole steps in Display P3, and half a one in a bright channel is a few of sRGB in a dark one, or
        // more next to black, where other light takes some.
        const qsizetype more = apartByMore(actual, expected, 1);
        QVERIFY2(more <= actual.sizeInBytes() / (isLit ? 500 : 1000), qPrintable(u"%1 values apart"_s.arg(more)));
        QVERIFY(apartByMore(actual, expected, 3) <= (isLit ? actual.sizeInBytes() / 5000 : 0));
    }

    QImage rendered()
    {
        m_control.polishItems();
        m_control.beginFrame();
        m_control.sync();
        m_control.render();
        m_control.endFrame();
        m_context.makeCurrent(&m_surface);
        return m_target->toImage().convertToFormat(QImage::Format_RGBX8888);
    }

    static bool matches(const QImage &actual, const QImage &expected)
    {
        return apart(actual, expected) <= 1;
    }

    static void compare(const QImage &actual, const QImage &expected)
    {
        QCOMPARE(actual.size(), expected.size());
        // They round halves differently.
        const int most = apart(actual, expected);
        QVERIFY2(most <= 1, qPrintable(u"%1 steps apart"_s.arg(most)));
    }

    static qsizetype apartByMore(const QImage &actual, const QImage &expected, int steps)
    {
        qsizetype count = 0;
        for (int y = 0; y < actual.height(); ++y) {
            const uchar *one = actual.constScanLine(y);
            const uchar *other = expected.constScanLine(y);
            for (int x = 0; x < actual.width() * 4; ++x)
                count += qAbs(one[x] - other[x]) > steps ? 1 : 0;
        }
        return count;
    }

    static int apart(const QImage &actual, const QImage &expected)
    {
        int most = 0;
        for (int y = 0; y < actual.height(); ++y) {
            const uchar *one = actual.constScanLine(y);
            const uchar *other = expected.constScanLine(y);
            for (int x = 0; x < actual.width() * 4; ++x)
                most = std::max(most, qAbs(one[x] - other[x]));
        }
        return most;
    }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    QOpenGLContext m_context;
    QOffscreenSurface m_surface;
    QQuickRenderControl m_control;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QOpenGLFramebufferObject> m_target;
};

QTEST_MAIN(TestPhotoPreview)
#include "tst_photopreview.moc"
