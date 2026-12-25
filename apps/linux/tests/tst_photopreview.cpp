#include "photopreview.h"

#include <QOffscreenSurface>
#include <QOpenGLContext>
#include <QOpenGLFramebufferObject>
#include <QQuickGraphicsDevice>
#include <QQuickRenderControl>
#include <QQuickRenderTarget>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

#include <algorithm>
#include <memory>

using namespace Qt::StringLiterals;
using elea::bridge::LightSetting;

namespace {

constexpr int kWidth = 320;
constexpr int kHeight = 200;

struct Amount
{
    LightSetting setting;
    quint8 index;
    qreal value;
};

// Every hue from dark to bright, beside a dark area with something in it and one without.
rust::Box<elea::bridge::Darkroom> room()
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
    return elea::bridge::new_darkroom(kWidth, kHeight, std::move(pixels));
}

} // namespace

Q_DECLARE_METATYPE(QList<Amount>)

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

        // The engine alone.
        Darkroom engine;
        engine.setDrawing(true);
        engine.open(m_library.get(), room(), settings->light());
        QTRY_VERIFY(engine.photo());

        PhotoEditor editor;
        PhotoPreview preview;
        preview.setSize(QSizeF(kWidth, kHeight));
        preview.setEditor(&editor);
        preview.setParentItem(m_window->contentItem());
        QVERIFY(!preview.isReady());
        editor.darkroom()->open(m_library.get(), room(), settings->light());
        QTRY_VERIFY(preview.isReady());
        QVERIFY(editor.darkroom()->photo()->drawn.isNull());
        QCOMPARE(preview.pixels(), QSize(kWidth, kHeight));
        const QImage expected = engine.photo()->drawn;
        compare(rendered(), expected);

        preview.setMirror(true);
        compare(rendered(), expected.flipped(Qt::Horizontal));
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

    static void compare(const QImage &actual, const QImage &expected)
    {
        QCOMPARE(actual.size(), expected.size());
        int most = 0;
        for (int y = 0; y < actual.height(); ++y) {
            const uchar *one = actual.constScanLine(y);
            const uchar *other = expected.constScanLine(y);
            for (int x = 0; x < actual.width() * 4; ++x)
                most = std::max(most, qAbs(one[x] - other[x]));
        }
        // They round halves differently.
        QVERIFY2(most <= 1, qPrintable(u"%1 steps apart"_s.arg(most)));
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
