#include "editlooks.h"
#include "editorcase.h"
#include "eyetool.h"
#include "heldworkers.h"
#include "photoversions.h"

#include <QColorSpace>
#include <QSignalSpy>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <array>
#include <cmath>
#include <iterator>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

namespace {

// One with something new everywhere, so that only the way back to where something was fits.
elea::bridge::OpenedEditor patterned()
{
    constexpr quint32 width = 300;
    constexpr quint32 height = 200;
    rust::Vec<std::uint8_t> pixels;
    pixels.reserve(size_t(width) * height * 4);
    for (quint32 y = 0; y < height; ++y) {
        for (quint32 x = 0; x < width; ++x) {
            for (const quint32 channel : {x * 255 / width, y * 255 / height, 255 - x * 255 / width, quint32(255)})
                pixels.push_back(std::uint8_t(channel));
        }
    }
    return {elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(width, height),
            elea::bridge::new_darkroom(width, height, std::move(pixels), false)};
}

// Skin with three eyes in it whose pupils are red, in as many pixels as asked for of the 1500 x 1000 the photo has. In a
// fifth of them the last one is too small to be sure of.
QImage redEyed(int width)
{
    constexpr std::array<std::array<double, 3>, 3> pupils = {{{300, 400, 30}, {700, 400, 30}, {1200, 400, 10}}};
    QImage image(width, width * 2 / 3, QImage::Format_RGBX8888);
    image.setColorSpace(QColorSpace::SRgb);
    const double scale = 1500.0 / width;
    for (int y = 0; y < image.height(); ++y) {
        for (int x = 0; x < width; ++x) {
            double off = 3;
            for (const auto &[left, top, radius] : pupils)
                off = std::min(off, std::hypot((x + 0.5) * scale - left, (y + 0.5) * scale - top) / radius);
            image.setPixelColor(x, y, off < 1 ? QColor(190, 40, 45) : off < 2 ? QColor(70, 105, 135) : QColor(205, 155, 130));
        }
    }
    return image;
}

elea::bridge::OpenedEditor redEyes()
{
    const QImage preview = redEyed(300);
    rust::Vec<std::uint8_t> pixels;
    pixels.reserve(size_t(preview.sizeInBytes()));
    std::copy_n(preview.constBits(), preview.sizeInBytes(), std::back_inserter(pixels));
    return {elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(1500, 1000),
            elea::bridge::new_darkroom(300, 200, std::move(pixels), false)};
}

// Four walls beside each other: grey in the light of a lamp, red, a window and the night.
elea::bridge::OpenedEditor lamplit()
{
    constexpr quint32 width = 400;
    constexpr quint32 height = 300;
    constexpr std::array<std::array<std::uint8_t, 4>, 4> walls = {
        {{200, 180, 150, 255}, {220, 30, 20, 255}, {255, 255, 250, 255}, {9, 8, 6, 255}}};
    rust::Vec<std::uint8_t> pixels;
    pixels.reserve(size_t(width) * height * 4);
    for (quint32 pixel = 0; pixel < width * height; ++pixel) {
        for (const std::uint8_t channel : walls[pixel % width / 100])
            pixels.push_back(channel);
    }
    return {elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(4000, 3000),
            elea::bridge::new_darkroom(width, height, std::move(pixels), false)};
}

// Two edits of a photo of 300 x 200 pixels, the second of which set the first one back.
elea::bridge::OpenedHistory twoEdits()
{
    const QByteArray plain = R"("mirrored":false,"quarterTurns":0,"straighten":0,"crop":{"left":0,"top":0,"width":1,"height":1})";
    const QByteArray bright = "{" + plain + R"(,"adjustments":{"exposure":1}})";
    const QByteArray both = "{" + plain + R"(,"adjustments":{"exposure":1,"contrast":-10}})";
    const QByteArray author = R"("author":{"id":"a","name":"Anna"})";
    const QByteArray entries = R"([{"id":1,"action":"edited",)" + author + R"(,"createdAt":"2026-12-01T10:00:00Z","edit":)" + both
        + R"(,"steps":[{"edit":)" + bright + R"(},{"edit":)" + both + R"(}],"undone":true},{"id":2,"action":"undone",)"
        + R"("author":null,"createdAt":"2026-12-02T10:00:00Z","edit":null,"steps":[],"undone":false}])";
    return {elea::bridge::ErrorKind::None, {},
            elea::bridge::history_of({entries.constData(), size_t(entries.size())}, 300, 200)};
}

// Upright bars as a camera sees them that looks up and is turned a little.
elea::bridge::OpenedEditor bars()
{
    constexpr quint32 width = 800;
    constexpr quint32 height = 600;
    const double half = std::hypot(width / 2.0, height / 2.0);
    rust::Vec<std::uint8_t> pixels;
    pixels.reserve(size_t(width) * height * 4);
    for (quint32 y = 0; y < height; ++y) {
        for (quint32 x = 0; x < width; ++x) {
            const double across = (x - width / 2.0) / half;
            const double down = (y - height / 2.0) / half;
            const double bar = (across + 0.03 * down) / (1 + 0.15 * down) * 8;
            const std::uint8_t bright = bar - std::floor(bar) < 0.5 ? 200 : 60;
            for (const std::uint8_t channel : {bright, bright, bright, std::uint8_t(255)})
                pixels.push_back(channel);
        }
    }
    return {elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(3200, 2400),
            elea::bridge::new_darkroom(width, height, std::move(pixels), false)};
}

elea::bridge::OpenedEditor refusal(elea::bridge::ErrorKind error)
{
    return {error, {}, elea::bridge::new_editor(1, 1), elea::bridge::new_darkroom(1, 1, {}, false)};
}

// Whether the photo shows the wrong way round.
bool isMirrored(const PhotoEditor &editor)
{
    const QMatrix4x4 placing = editor.placing();
    return placing(0, 0) * placing(1, 1) < placing(0, 1) * placing(1, 0);
}

} // namespace

class TestPhotoEditor : public EditorCase
{
    Q_OBJECT

private slots:
    void turnsMirrorsAndGoesBackAndForth()
    {
        PhotoEditor editor;
        editor.setResult(photo(3000, 2000));
        QCOMPARE(editor.status(), PhotoEditor::Status::Ready);
        QVERIFY(editor.isPlain() && !editor.isUnsaved() && !editor.canUndo() && !editor.canRedo());
        QCOMPARE(editor.crop(), QRectF(0, 0, 3000, 2000));

        editor.turn(1);
        QCOMPARE(turned(editor), 90.0);
        QCOMPARE(editor.frame(), QSizeF(2000, 3000));
        QCOMPARE(editor.photo(), QSizeF(3000, 2000));
        QCOMPARE(editor.pixels(), QSize(2000, 3000));
        QVERIFY(!editor.isPlain() && editor.isUnsaved());
        editor.mirror();
        QVERIFY(isMirrored(editor));
        editor.undo();
        QVERIFY(!isMirrored(editor) && editor.canRedo());
        editor.undo();
        QVERIFY(editor.isPlain() && !editor.isUnsaved() && !editor.canUndo());
        editor.redo();
        QCOMPARE(turned(editor), 90.0);
        editor.reset();
        QVERIFY(editor.isPlain() && editor.canUndo() && !editor.canRedo());
    }

    void cutsToARatioEitherWay()
    {
        PhotoEditor editor;
        editor.setResult(photo(3000, 2000));
        QVERIFY(!editor.hasOrientation());
        editor.setRatio(PhotoEditor::Ratio::Square);
        QCOMPARE(editor.pixels(), QSize(2000, 2000));
        QVERIFY(!editor.hasOrientation());
        editor.setRatio(PhotoEditor::Ratio::SixteenToNine);
        QCOMPARE(editor.ratio(), PhotoEditor::Ratio::SixteenToNine);
        QVERIFY(editor.hasOrientation() && !editor.isUpright());
        QVERIFY(qAbs(editor.crop().width() / editor.crop().height() - 16.0 / 9) < 0.01);
        editor.setUpright(true);
        QVERIFY(editor.isUpright());
        QVERIFY(qAbs(editor.crop().height() / editor.crop().width() - 16.0 / 9) < 0.01);
    }

    void dragsWithinThePhoto()
    {
        PhotoEditor editor;
        editor.setResult(photo(3000, 2000));
        editor.grab();
        editor.drag(-1, -1, 300, 200);
        editor.drag(-1, -1, 600, 400);
        editor.settle();
        QCOMPARE(editor.crop(), QRectF(600, 400, 2400, 1600));
        editor.grab();
        editor.drag(0, 0, -9000, -100);
        editor.settle();
        QCOMPARE(editor.crop(), QRectF(0, 300, 2400, 1600));
        // They followed each other so soon that they are one step.
        editor.undo();
        QVERIFY(editor.isPlain());
    }

    void aTinyPhotoTakesOnlyWhatItIsLargeEnoughFor()
    {
        PhotoEditor editor;
        editor.setResult(photo(60, 40));
        QVERIFY(editor.takesRatio(PhotoEditor::Ratio::Original));
        QVERIFY(!editor.takesRatio(PhotoEditor::Ratio::SixteenToNine));
        editor.setRatio(PhotoEditor::Ratio::SixteenToNine);
        editor.straighten(45);
        QVERIFY(editor.straightened() < 45);
        QVERIFY(QRectF(QPointF(), editor.frame()).contains(editor.crop()));
        QVERIFY(editor.pixels().width() > 0 && editor.pixels().height() > 0);
    }

    void saysWhyAPhotoCannotBeOpened()
    {
        PhotoEditor editor;
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        editor.setKey(5);
        QCOMPARE(editor.status(), PhotoEditor::Status::Loading);
        // Nobody is signed in.
        QTRY_COMPARE(editor.status(), PhotoEditor::Status::Failed);
        QVERIFY(editor.problem() != PhotoLibrary::Problem::None);
        QVERIFY(editor.original().isEmpty() && !editor.darkroom()->photo());
        QVERIFY(!editor.save().isValid());

        editor.setResult(refusal(elea::bridge::ErrorKind::LaterEdit));
        QCOMPARE(editor.problem(), PhotoLibrary::Problem::LaterEdit);
        editor.setKey(-1);
        QCOMPARE(editor.status(), PhotoEditor::Status::Closed);
        QCOMPARE(editor.problem(), PhotoLibrary::Problem::None);
    }

    void aPhotoLeftBehindDoesNotOpenAnyMore()
    {
        PhotoEditor editor;
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        editor.setKey(5);
        editor.setKey(-1);
        QSignalSpy opened(&editor, &PhotoEditor::opened);
        QVERIFY(m_library->workers().waitForDone());
        QCoreApplication::processEvents();
        QCOMPARE(opened.count(), 0);
        QCOMPARE(editor.status(), PhotoEditor::Status::Closed);
    }

    void keysEditInTheView()
    {
        show(photo(3000, 2000));
        QTest::keyClick(m_window.get(), Qt::Key_R);
        QCOMPARE(turned(*editor()), 90.0);
        QTest::keyClick(m_window.get(), Qt::Key_R, Qt::ShiftModifier);
        QCOMPARE(turned(*editor()), 0.0);
        QTest::keyClick(m_window.get(), Qt::Key_M);
        QVERIFY(isMirrored(*editor()));
        QTest::keyClick(m_window.get(), Qt::Key_Z, Qt::ControlModifier);
        QVERIFY(!isMirrored(*editor()));
        QTest::keyClick(m_window.get(), Qt::Key_Y, Qt::ControlModifier);
        QVERIFY(isMirrored(*editor()));
        QTest::keyClick(m_window.get(), Qt::Key_Z, Qt::ControlModifier);
        QTest::keyClick(m_window.get(), Qt::Key_Z, Qt::ControlModifier | Qt::ShiftModifier);
        QVERIFY(isMirrored(*editor()));
    }

    void theCropIsDraggedAndMovedByKeys()
    {
        show(photo(3000, 2000));
        open(Part::Crop);
        auto *corner = part("topLeftCorner");
        const QPoint from = middleOf(corner);
        const qreal scaling = part("crop")->width() / 3000;
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, from);
        QTest::mouseMove(m_window.get(), from + QPoint(50, 30));
        QTest::mouseMove(m_window.get(), from + QPoint(100, 60));
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, from + QPoint(100, 60));
        QVERIFY(qAbs(editor()->crop().x() - 100 / scaling) < 2);
        QVERIFY(qAbs(editor()->crop().y() - 60 / scaling) < 2);
        QCOMPARE(editor()->crop().right(), 3000.0);

        part("cropArea")->forceActiveFocus();
        const QRectF before = editor()->crop();
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QVERIFY(qAbs(editor()->crop().x() - (before.x() - 30)) < 0.01);
        QCOMPARE(editor()->crop().width(), before.width());
        part("leftSide")->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right, Qt::ShiftModifier);
        QVERIFY(qAbs(editor()->crop().width() - (before.width() - 300)) < 0.01);
    }

    void takesDegreesAndGivesTheKeysBack_data()
    {
        QTest::addColumn<QLocale>("locale");
        QTest::addColumn<QString>("typed");
        QTest::addColumn<double>("read");
        QTest::newRow("English") << QLocale(QLocale::English) << u"12.5"_s << 12.5;
        QTest::newRow("English, with a comma") << QLocale(QLocale::English) << u"12,5"_s << 12.5;
        QTest::newRow("German") << QLocale(QLocale::German) << u"12,5"_s << 12.5;
        QTest::newRow("German, typed on a number pad") << QLocale(QLocale::German) << u"12.5"_s << 12.5;
        QTest::newRow("with a plus") << QLocale(QLocale::English) << u"+3.5°"_s << 3.5;
        QTest::newRow("with a minus") << QLocale(QLocale::German) << u"-3,5"_s << -3.5;
        QTest::newRow("with a real minus sign") << QLocale(QLocale::German) << u"−3,5"_s << -3.5;
    }

    void takesDegreesAndGivesTheKeysBack()
    {
        QFETCH(const QLocale, locale);
        QFETCH(const QString, typed);
        QFETCH(const double, read);
        QLocale::setDefault(locale);
        show(photo(3000, 2000));
        open(Part::Crop);
        auto *degrees = part("degrees");
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(degrees));
        QTest::keyClick(m_window.get(), Qt::Key_A, Qt::ControlModifier);
        for (const QChar sign : typed)
            QTest::sendKeyEvent(QTest::Click, m_window.get(), Qt::Key_unknown, QString(sign), Qt::NoModifier);
        QCOMPARE(editor()->straightened(), 0.0);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(editor()->straightened(), read);
        QTest::keyClick(m_window.get(), Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(editor()->straightened(), 0.0);
        QCOMPARE(degrees->property("value").toInt(), 0);
        QCOMPARE(part("straighten")->property("value").toReal(), 0.0);
    }

    void takesDegreesFromTheSignsBesideThem()
    {
        show(photo(3000, 2000));
        open(Part::Crop);
        auto *degrees = part("degrees");
        const auto at = [&](qreal x) { return degrees->mapToScene({x, degrees->height() / 2}).toPoint(); };
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(degrees->width() - 14));
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(degrees->width() - 14));
        QCOMPARE(editor()->straightened(), 0.2);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(14));
        QCOMPARE(editor()->straightened(), 0.1);
    }

    void showsTheOriginalForATapOrWhileHeld()
    {
        show(photo(3000, 2000));
        open(Part::Crop);
        editor()->turn(1);
        const auto shown = [this] { return part("original")->isVisible() && !part("cropFrame")->isVisible(); };
        compare();
        QVERIFY(shown());
        QCOMPARE(part("originalNote")->property("text").toString(), u"Original"_s);
        compare();
        QVERIFY(!shown());

        QTest::keyPress(m_window.get(), Qt::Key_O);
        QVERIFY(shown());
        QTest::qWait(400);
        QTest::keyRelease(m_window.get(), Qt::Key_O);
        QVERIFY(!shown());

        // What changes has to be seen.
        compare();
        QTest::keyClick(m_window.get(), Qt::Key_R);
        QVERIFY(!shown());
        QCOMPARE(turned(*editor()), 180.0);
    }

    void slidersAreMovedAndSetBackByKeys()
    {
        show(photo(3000, 2000));
        open(Part::Light);
        auto *slider = find(amount(Setting::Exposure), u"slider"_s);
        slider->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QCOMPARE(value(LightSetting::Exposure), 0.05);
        QTest::keyClick(m_window.get(), Qt::Key_Right, Qt::ShiftModifier);
        QVERIFY(qAbs(value(LightSetting::Exposure) - 0.55) < 1e-9);
        QVERIFY(qAbs(slider->property("value").toReal() - 0.55) < 1e-9);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(value(LightSetting::Exposure), 0.0);
        QCOMPARE(slider->property("value").toReal(), 0.0);

        // Below nothing there is no evening out.
        find(amount(Setting::EvenLight), u"slider"_s)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Left, Qt::ShiftModifier);
        QCOMPARE(value(LightSetting::EvenLight), 0.0);
        QVERIFY(editor()->isPlain());
    }

    void aDoubleClickSetsASliderBack()
    {
        show(photo(3000, 2000));
        open(Part::Light);
        auto *contrast = amount(Setting::Contrast);
        auto *slider = find(contrast, u"slider"_s);
        const auto set = [this] {
            editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Contrast, 0, 40); });
        };
        set();
        const QPoint place = slider->mapToScene(QPointF(slider->width() * 0.8, slider->height() / 2)).toPoint();
        QTest::mouseDClick(m_window.get(), Qt::LeftButton, {}, place);
        QTRY_COMPARE(value(LightSetting::Contrast), 0.0);
        QCOMPARE(slider->property("value").toReal(), 0.0);

        // On the name as well.
        set();
        QCOMPARE(slider->property("value").toReal(), 40.0);
        QTest::mouseDClick(m_window.get(), Qt::LeftButton, {}, contrast->mapToScene(QPointF(10, contrast->height() / 2)).toPoint());
        QTRY_COMPARE(value(LightSetting::Contrast), 0.0);
    }

    void fieldsTakeNumbers_data()
    {
        QTest::addColumn<QLocale>("locale");
        QTest::addColumn<QString>("typed");
        QTest::addColumn<double>("exposure");
        QTest::addColumn<QString>("shown");
        const QLocale english(QLocale::English);
        const QLocale german(QLocale::German);
        QTest::newRow("English") << english << u"1.25"_s << 1.25 << u"+1.25"_s;
        QTest::newRow("German") << german << u"-1,25"_s << -1.25 << u"-1,25"_s;
        QTest::newRow("German, typed on a number pad") << german << u"+1.5"_s << 1.5 << u"+1,50"_s;
        QTest::newRow("too much") << english << u"400"_s << 5.0 << u"+5"_s;
        QTest::newRow("emptied") << english << QString() << 0.0 << u"0"_s;
        QTest::newRow("only a sign") << english << u"-"_s << 0.5 << u"+0.50"_s;
        // The keys of the editor are letters while one types.
        QTest::newRow("letters") << english << u"mr1"_s << 1.0 << u"+1"_s;
    }

    void fieldsTakeNumbers()
    {
        QFETCH(const QLocale, locale);
        QFETCH(const QString, typed);
        QFETCH(const double, exposure);
        QFETCH(const QString, shown);
        QLocale::setDefault(locale);
        show(photo(3000, 2000));
        open(Part::Light);
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Exposure, 0, 0.5); });
        editor()->settle();
        auto *field = find(amount(Setting::Exposure), u"field"_s);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(field));
        QTest::keyClick(m_window.get(), Qt::Key_A, Qt::ControlModifier);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        for (const QChar letter : typed)
            QTest::keyClick(m_window.get(), letter.toLatin1());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(value(LightSetting::Exposure), exposure);
        QCOMPARE(field->property("displayText").toString(), shown);
        QVERIFY(!isMirrored(*editor()));
        QCOMPARE(turned(*editor()), 0.0);
        // The keys belong to the editor again.
        QTest::keyClick(m_window.get(), Qt::Key_M);
        QVERIFY(isMirrored(*editor()));
    }

    void rangesAndTonesHaveTheirOwnValues()
    {
        show(photo(3000, 2000));
        open(Part::Colour);
        QVERIFY(!amount(Setting::RangeHue)->isVisible());
        open("ranges");
        click("range5");
        find(amount(Setting::RangeHue), u"slider"_s)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right, Qt::ShiftModifier);
        QCOMPARE(value(LightSetting::RangeHue, 5), 10.0);
        QCOMPARE(value(LightSetting::RangeHue, 0), 0.0);
        click("range0");
        QCOMPARE(find(amount(Setting::RangeHue), u"slider"_s)->property("value").toReal(), 0.0);
        QVERIFY(editor()->isRanged() && !editor()->isGraded());

        open("grading");
        click("tone2");
        find(amount(Setting::ToneSaturation), u"slider"_s)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right, Qt::ShiftModifier);
        QCOMPARE(value(LightSetting::ToneSaturation, 2), 10.0);
        QVERIFY(editor()->isGraded());

        // Each section is set back on its own, and the focus stays with it.
        auto *button = find(part("ranges"), u"resetSection"_s);
        QVERIFY(button->isVisible());
        button->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QVERIFY(!editor()->isRanged() && editor()->isGraded());
        QVERIFY(!button->isVisible());
        QVERIFY(find(part("ranges"), u"opener"_s)->hasActiveFocus());
    }

    void curvesAreDrawnByThePointer()
    {
        show(photo(3000, 2000));
        open(Part::Light);
        open("toneCurve");
        auto *area = part("curveArea");
        const auto place = [area](qreal x, qreal y) {
            return area->mapToScene(QPointF(x / 255 * area->width(), (1 - y / 255) * area->height())).toPoint();
        };
        QVERIFY(area->width() > 200);
        bringIntoView(area);
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, place(100, 100));
        QTest::mouseMove(m_window.get(), place(100, 130));
        QTest::mouseMove(m_window.get(), place(100, 160));
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, place(100, 160));
        QCOMPARE(points().size(), 3);
        QVERIFY(qAbs(points()[1].x() - 100) < 2 && qAbs(points()[1].y() - 160) < 2);
        QVERIFY(part("point1")->hasActiveFocus());

        // The end keeps its place at the side.
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, place(253, 253));
        QTest::mouseMove(m_window.get(), place(251, 230));
        QTest::mouseMove(m_window.get(), place(250, 200));
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, place(250, 200));
        QCOMPARE(points().size(), 3);
        QVERIFY(qAbs(points()[2].y() - 200) < 2);

        QTest::mouseDClick(m_window.get(), Qt::LeftButton, {}, place(100, 160));
        QCOMPARE(points().size(), 2);
        QVERIFY(editor()->isCurved());
        click("resetSection", part("toneCurve"));
        QVERIFY(!editor()->isCurved() && editor()->canUndo());
    }

    void curvesAreDrawnByKeys()
    {
        show(photo(3000, 2000));
        open(Part::Light);
        open("toneCurve");
        click("channel2");
        click("addPoint");
        QCOMPARE(points().size(), 2);
        QCOMPARE(points(CurveChannel::Green).size(), 3);
        QVERIFY(part("point1")->hasActiveFocus());
        const QPointF before = points(CurveChannel::Green)[1];
        QTest::keyClick(m_window.get(), Qt::Key_Up, Qt::ShiftModifier);
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QCOMPARE(points(CurveChannel::Green)[1], before + QPointF(-1, 10));

        // The ends stay.
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(points(CurveChannel::Green).size(), 2);
        QVERIFY(part("point0")->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(points(CurveChannel::Green).size(), 2);
        QVERIFY(!part("removePoint")->isEnabled());

        // Level before its first point, the diagonal does something.
        QVERIFY(!editor()->isCurved());
        for (const Qt::Key key : { Qt::Key_Right, Qt::Key_Up })
            QTest::keyClick(m_window.get(), key, Qt::ShiftModifier);
        QCOMPARE(points(CurveChannel::Green)[0], QPointF(10, 10));
        QVERIFY(editor()->isCurved());
    }

    void lightAndColourAreTakenToAnotherPhoto()
    {
        show(photo(3000, 2000));
        const auto note = [this] { return part("originalNote")->property("text").toString(); };
        QTest::keyClick(m_window.get(), Qt::Key_V);
        QVERIFY(editor()->isPlain());
        QVERIFY(note().contains(u"(C)"_s));
        QTest::keyClick(m_window.get(), Qt::Key_C);
        QVERIFY(note().startsWith(u"This photo has no"_s));

        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Contrast, 0, 40); });
        editor()->turn(1);
        QTest::keyClick(m_window.get(), Qt::Key_C, Qt::ControlModifier);
        QVERIFY(note().contains(u"copied"_s));

        editor()->setResult(photo(2000, 1000));
        QTRY_VERIFY(m_view->property("ready").toBool());
        QCOMPARE(value(LightSetting::Contrast), 0.0);
        QTest::keyClick(m_window.get(), Qt::Key_V, Qt::ControlModifier);
        QCOMPARE(value(LightSetting::Contrast), 40.0);
        // The turn belongs to the other one.
        QCOMPARE(turned(*editor()), 0.0);
        QVERIFY(editor()->isUnsaved());
    }

    void comparesWithoutLightAndColourWhereTheyAreChanged()
    {
        show(photo(3000, 2000));
        editor()->setRatio(PhotoEditor::Ratio::Square);
        open(Part::Colour);
        QVERIFY(!part("cropFrame")->isVisible());
        compare();
        QVERIFY(part("picture")->isVisible() && part("picture")->property("uncoloured").toBool());
        QVERIFY(!part("original")->isVisible());
        QVERIFY(!part("vignette")->isVisible());
        QCOMPARE(part("originalNote")->property("text").toString(), u"Without light and colour"_s);
        open(Part::Crop);
        QVERIFY(!part("picture")->isVisible() && part("original")->isVisible());
    }

    void showsLightAndColourWithoutAGraphicsCard()
    {
        show(photo(300, 200));
        const auto middle = [this] {
            return qGray(m_window->grabWindow().pixel(middleOf(part("picture"))));
        };
        QTRY_VERIFY(qAbs(middle() - 128) <= 1);
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Exposure, 0, 1); });
        QTRY_VERIFY(middle() > 160);
        QCOMPARE(editor()->histogram().size(), 3);
    }

    // Here the photo is known to no server, so looks are laid on exactly as they are.
    void looksAreLaidOnAndMixed()
    {
        show(photo(300, 200));
        open(Part::Looks);
        auto *looks = m_view->findChild<EditLooks *>(u"looks"_s);
        QVERIFY(looks);
        QCOMPARE(looks->collections().size(), 1);
        QVERIFY(!part("collection")->isVisible() && !part("chosenLook")->isVisible());
        QCOMPARE(looks->data(looks->index(0), EditLooks::NameRole).toString(), u"None"_s);
        QVERIFY(looks->data(looks->index(0), EditLooks::ChosenRole).toBool());
        // In this light there is no picture of it yet.
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Exposure, 0, 1); });
        looks->choose(2);
        QVERIFY(!looks->isStyled());
        QVERIFY(looks->data(looks->index(2), EditLooks::AwaitedRole).toBool());
        QTRY_VERIFY(looks->isStyled());
        QVERIFY(!looks->data(looks->index(2), EditLooks::AwaitedRole).toBool());
        QCOMPARE(looks->styleName(), u"Clear"_s);
        QVERIFY(looks->isExact() && !looks->canChangeExact() && !looks->isCorrection());
        QCOMPARE(looks->problem(), EditLooks::Problem::Failed);
        QVERIFY(part("problem")->isVisible() && part("chosenLook")->isVisible());

        QTRY_VERIFY(!looks->data(looks->index(1), EditLooks::UsableRole).toBool());
        QVERIFY(!part("look1")->isEnabled());
        looks->choose(1);
        QCOMPARE(looks->row(), 2);
        const int last = looks->rowCount() - 1;
        QTRY_VERIFY(!looks->data(looks->index(last), EditLooks::PictureRole).value<QImage>().isNull());
        settleLayout();
        click(qPrintable(u"look%1"_s.arg(last)));
        QCOMPARE(looks->row(), last);

        QQuickItem *slider = find(part("strength"), u"slider"_s);
        slider->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(m_window.get(), Qt::Key_Left, Qt::ShiftModifier);
        QTest::keyClick(m_window.get(), Qt::Key_Left, Qt::ShiftModifier);
        QCOMPARE(value(LightSetting::Strength), 80.0);
        editor()->undo();
        QCOMPARE(value(LightSetting::Strength), 100.0);
        QCOMPARE(looks->row(), last);
        editor()->undo();
        QCOMPARE(looks->row(), 2);
        settleLayout();
        click("look0");
        QVERIFY(!looks->isStyled());
        QCOMPARE(value(LightSetting::Exposure), 1.0);
    }

    void looksAreReachedByKeys()
    {
        show(photo(300, 200));
        open(Part::Looks);
        QTRY_VERIFY(!part("look1")->isEnabled());
        part("look0")->forceActiveFocus(Qt::TabFocusReason);
        // Past the correction, which can be laid on no photo no server knows.
        for (const Qt::Key key : {Qt::Key_Left, Qt::Key_Right, Qt::Key_Right, Qt::Key_Down, Qt::Key_Down, Qt::Key_Up})
            QTest::keyClick(m_window.get(), key);
        QVERIFY(part("look6")->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        auto *looks = m_view->findChild<EditLooks *>(u"looks"_s);
        QTRY_COMPARE(looks->row(), 6);
        QVERIFY(part("look6")->hasActiveFocus());
        // Out of the tiles at once, to what the look brought with it.
        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QVERIFY(find(part("strength"), u"slider"_s)->hasActiveFocus());
        QVERIFY(isInView(part("strength")));
        // Before the tiles is what is done with a look.
        QTest::keyClick(m_window.get(), Qt::Key_Backtab, Qt::ShiftModifier);
        QTest::keyClick(m_window.get(), Qt::Key_Backtab, Qt::ShiftModifier);
        QVERIFY(part("savePreset")->hasActiveFocus());
        QVERIFY(isInView(part("savePreset")));
    }

    void looksFollowTheSettings()
    {
        show(photo(300, 200));
        open(Part::Looks);
        auto *looks = m_view->findChild<EditLooks *>(u"looks"_s);
        const auto grey = [&] {
            const auto picture = looks->data(looks->index(0), EditLooks::PictureRole).value<QImage>();
            return picture.isNull() ? -1 : qGray(picture.pixel(picture.rect().center()));
        };
        QTRY_COMPARE(grey(), 128);
        editor()->change([](elea::bridge::Editor &editor) { editor.set_amount(LightSetting::Exposure, 0, 1); });
        QTRY_VERIFY(grey() > 160);
        looks->choose(2);
        QTRY_COMPARE(looks->row(), 2);
        QCOMPARE(value(LightSetting::Exposure), 1.0);
        looks->choose(0);
        QCOMPARE(value(LightSetting::Exposure), 1.0);
        QVERIFY(editor()->isUnsaved());

        // Out of sight they rest.
        open(Part::Light);
        editor()->change([](elea::bridge::Editor &editor) { editor.set_amount(LightSetting::Exposure, 0, 0); });
        QTest::qWait(400);
        QVERIFY(grey() > 160);
        open(Part::Looks);
        QTRY_COMPARE(grey(), 128);
    }

    void masksAreAddedChosenAndRemoved()
    {
        show(photo(300, 200));
        openMasks();
        const auto *masks = tool();
        QVERIFY(part("noMasks")->isVisible() && !part("maskArea")->property("shown").toBool());
        pick("addMask", "addMaskMenu", "addCircle");
        QCOMPARE(masks->chosen(), 0);
        QCOMPARE(masks->kind(), MaskTool::Kind::Circle);
        QVERIFY(!part("noMasks")->isVisible() && part("maskFrame")->isVisible());
        QTRY_VERIFY(part("maskArea")->property("shown").toBool());
        pick("addMask", "addMaskMenu", "addGradient");
        pick("addMask", "addMaskMenu", "addCircle");
        QCOMPARE(chips(), (QStringList{u"Circle 1"_s, u"Gradient 1"_s, u"Circle 2"_s}));
        QCOMPARE(masks->chosen(), 2);

        settleLayout();
        click("mask1");
        QCOMPARE(masks->kind(), MaskTool::Kind::Gradient);
        QVERIFY(!part("feather")->isVisible());
        click("invert");
        QVERIFY(masks->isInverted() && part("invert")->property("on").toBool());
        pick("maskMore", "maskMenu", "duplicateMask");
        QCOMPARE(masks->chosen(), 3);
        QVERIFY(masks->isInverted());
        while (masks->canAdd())
            tool()->add(MaskTool::Kind::Circle);
        QCOMPARE(masks->names().size(), 8);
        QVERIFY(!part("addMask")->isEnabled());

        pick("maskMore", "maskMenu", "removeMask");
        QCOMPARE(masks->chosen(), 6);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(masks->names().size(), 6);
        editor()->undo();
        QCOMPARE(masks->names().size(), 7);
        editor()->reset();
        QVERIFY(part("noMasks")->isVisible() && !part("maskFrame")->isVisible());
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QVERIFY(editor()->isPlain());
    }

    void aMaskGetsFurtherShapes()
    {
        show(photo(300, 200));
        openMasks();
        const auto *masks = tool();
        tool()->add(MaskTool::Kind::Gradient);
        QVERIFY2(!m_view->findChild<QObject *>(u"subtractMenu"_s)->property("offered").toBool(), "an older server refuses them");
        QVERIFY(m_view->setProperty("maskShapes", true));
        QVERIFY(shapes().isEmpty() && !part("otherShapes")->isVisible());
        pickShape("subtractMenu", "subtractCircle");
        QCOMPARE(shapes(), (QStringList{u"Gradient"_s, u"Subtract: Circle"_s}));
        QCOMPARE(chips(), QStringList{u"Gradient 1"_s});
        QCOMPARE(masks->shape(), 1);
        QCOMPARE(masks->kind(), MaskTool::Kind::Circle);
        QVERIFY(part("feather")->isVisible() && part("otherShapes")->isVisible() && part("maskFrame")->isVisible());
        QCOMPARE(masks->otherLines().size(), 2);
        pickShape("uniteMenu", "uniteCircle");
        pickShape("subtractMenu", "subtractCircle");
        QCOMPARE(shapes(), (QStringList{u"Gradient"_s, u"Subtract: Circle 1"_s, u"Add: Circle"_s, u"Subtract: Circle 2"_s}));

        // Only the chosen one is moved.
        settleLayout();
        click("shape1");
        const QPointF before = masks->grips().front();
        const QPoint from = middleOf(part("maskHandle0"));
        drag(from, from + QPoint(30, 0));
        QVERIFY(masks->grips().front().x() > before.x() + 5);
        tool()->choose(0, 3);
        QCOMPARE(masks->grips().front(), before);

        tool()->choose(0, 1);
        pick("maskMore", "maskMenu", "joinWithin");
        QCOMPARE(masks->joining(), MaskTool::Joining::Within);
        pick("maskMore", "maskMenu", "invertShape");
        QCOMPARE(masks->joining(), MaskTool::Joining::Subtract);
        pick("maskMore", "maskMenu", "joinAdd");
        pick("maskMore", "maskMenu", "invertShape");
        QCOMPARE(part("shape1")->property("note").toString(), u"Inverted"_s);
        QCOMPARE(shapes().at(1), u"Add: Circle 1"_s);
        pick("maskMore", "maskMenu", "removeShape");
        QCOMPARE(shapes(), (QStringList{u"Gradient"_s, u"Add: Circle"_s, u"Subtract: Circle"_s}));
        QCOMPARE(masks->shape(), 0);
        QVERIFY(!item("joinAdd")->property("visible").toBool() && !item("removeShape")->property("visible").toBool());

        // The key takes the chosen one, and with the first the whole mask.
        tool()->choose(0, 2);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(shapes().size(), 2);
        QCOMPARE(masks->shape(), 1);
        tool()->choose(0, 0);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QVERIFY(masks->names().isEmpty());
        editor()->undo();
        QCOMPARE(shapes().size(), 2);
        openHistory();
        QCOMPARE(titles().mid(0, 4), (QStringList{u"Reset"_s, u"Gradient 1: Circle removed"_s,
                                                  u"Gradient 1: Circle removed"_s, u"Gradient 1 changed"_s}));
        QCOMPARE(titles().last(2), (QStringList{u"Gradient 1 added"_s, u"As it was opened"_s}));
        QCOMPARE(titles().at(titles().size() - 3), u"Gradient 1: Circle subtracted"_s);
    }

    void theMenuOfAMaskOpensBelowItsButton()
    {
        show(photo(300, 200));
        openMasks();
        tool()->add(MaskTool::Kind::Circle);
        settleLayout();
        click("maskMore");
        const auto *menu = m_view->findChild<QObject *>(u"maskMenu"_s);
        QVERIFY(menu);
        QTRY_VERIFY(menu->property("opened").toBool());
        const QQuickItem *button = part("maskMore");
        const auto side = [menu](const char *name) { return menu->property(name).toReal(); };
        QCOMPARE(side("y"), button->height() + 6);
        QCOMPARE(side("x") + side("width"), button->width());
    }

    void aFurtherShapeBeginsWithAStroke()
    {
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("maskShapes", true));
        tool()->add(MaskTool::Kind::Circle);
        const auto covered = [&] {
            const QImage picture = qobject_cast<MaskAreaLayer *>(part("maskArea"))->picture();
            return picture.isNull() ? -1 : qAlpha(picture.pixel(picture.rect().center()));
        };
        QTRY_VERIFY(covered() > 100);
        tool()->setErasing(true);
        pickShape("subtractMenu", "subtractBrush");
        QVERIFY(tool()->beginsShape() && tool()->isPainting() && !tool()->isErasing() && !part("paints")->isVisible());
        QCOMPARE(shapes(), (QStringList{u"Circle"_s, u"Subtract: Brush"_s}));
        QVERIFY(part("brushLayer")->isVisible() && part("otherShapes")->isVisible());
        const int steps = int(editor()->settings().step());
        const QPoint middle = middleOf(part("brushLayer"));
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, middle - QPoint(20, 0));
        QTest::mouseMove(m_window.get(), middle + QPoint(20, 0));
        QTRY_VERIFY2(covered() < 20, "it is taken away while it is drawn");
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, middle + QPoint(20, 0));
        QVERIFY(!tool()->beginsShape());
        QCOMPARE(int(editor()->settings().step()), steps + 1);
        QCOMPARE(tool()->shape(), 1);
        QTRY_VERIFY(covered() < 20);
        tool()->setErasing(true);
        drag(middle - QPoint(30, 0), middle + QPoint(30, 0));
        QTRY_VERIFY2(covered() > 100, "erased from what is taken away");
        // On one that the mask is only within, painting adds to that as well.
        tool()->setJoining(MaskTool::Joining::Within);
        QTRY_VERIFY(covered() < 20);
        tool()->setErasing(false);
        drag(middle - QPoint(30, 0), middle + QPoint(30, 0));
        QTRY_VERIFY(covered() > 100);
        while (!tool()->beginsShape())
            editor()->undo();
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QVERIFY(!tool()->beginsShape() && shapes().isEmpty());
        QCOMPARE(chips(), QStringList{u"Circle 1"_s});
    }

    void thereAreOnlySoManyShapes()
    {
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("maskShapes", true));
        tool()->add(MaskTool::Kind::Circle);
        while (tool()->shapesFull() == MaskTool::Full::Nothing)
            tool()->addShape(MaskTool::Kind::Circle, MaskTool::Joining::Add);
        QCOMPARE(tool()->shapes().size(), 8);
        QCOMPARE(tool()->shapesFull(), MaskTool::Full::Parts);
        tool()->addShape(MaskTool::Kind::Circle, MaskTool::Joining::Add);
        tool()->beginShape(MaskTool::Joining::Add);
        QCOMPARE(tool()->shapes().size(), 8);
        QVERIFY(!item("uniteCircle")->isEnabled() && part("addMask")->isEnabled());
        QCOMPARE(item("shapesProblem")->property("text").toString(), u"A mask has at most 8 shapes."_s);
        tool()->duplicate();
        tool()->duplicate();
        QCOMPARE(tool()->copyFull(), MaskTool::Full::Shapes);
        tool()->duplicate();
        QCOMPARE(chips().size(), 3);
        QVERIFY(!tool()->canAdd() && !part("addMask")->isEnabled());
        QCOMPARE(part("addMask")->property("tip").toString(), u"The masks of a photo have at most 24 shapes together."_s);
        tool()->choose(0, 7);
        tool()->removeShape();
        QCOMPARE(tool()->copyFull(), MaskTool::Full::Shapes);
        QVERIFY(tool()->canAdd());
    }

    void aRangeMayLeaveEverythingElse()
    {
        show(photo(300, 200));
        openMasks();
        tool()->add(MaskTool::Kind::Circle);
        tool()->setRange(0, 20);
        editor()->settle();
        settleLayout();
        QVERIFY2(!part("rangeSides")->isVisible(), "an older server refuses it");
        QVERIFY(m_view->setProperty("maskShapes", true));
        settleLayout();
        QVERIFY(part("rangeSides")->isVisible() && !tool()->isButRange());
        const auto covered = [&] {
            const QImage picture = qobject_cast<MaskAreaLayer *>(part("maskArea"))->picture();
            return picture.isNull() ? -1 : qAlpha(picture.pixel(picture.rect().center()));
        };
        QTRY_VERIFY2(covered() < 20 && covered() >= 0, "the photo is grey");
        click("but", part("rangeSides"));
        QVERIFY(tool()->isButRange());
        QTRY_VERIFY(covered() > 100);
        tool()->setRange(0, 100);
        editor()->settle();
        settleLayout();
        QVERIFY2(tool()->isButRange() && part("rangeSides")->isVisible(), "it is to be turned back");
        click("only", part("rangeSides"));
        QVERIFY(!tool()->isButRange() && !part("rangeSides")->isVisible());
    }

    void aMaskIsMovedAndTurnedByThePointerAndByKeys()
    {
        show(photo(300, 200));
        openMasks();
        tool()->add(MaskTool::Kind::Circle);
        settleLayout();
        const qreal scaling = part("picture")->width() / 300;
        const auto middle = [this] { return tool()->grips().front(); };
        const auto apart = [](QPointF one, QPointF other) { return QLineF(one, other).length(); };
        const QPointF before = middle();
        const QPoint from = middleOf(part("maskHandle0"));
        drag(from, from + QPoint(30, -20));
        QVERIFY(apart(middle(), before + QPointF(30, -20) / scaling) < 1);
        QVERIFY(!tool()->isReshaping());
        editor()->undo();
        QVERIFY(apart(middle(), before) < 0.01);

        // Within its edge it is moved as well, on the edge it grows, and beside it nothing happens.
        const auto width = [&] { return apart(tool()->grips()[1], tool()->grips()[2]); };
        const qreal wide = width();
        drag(from + QPoint(26, 26), from + QPoint(36, 36));
        QVERIFY(apart(middle(), before + QPointF(10, 10) / scaling) < 1);
        QCOMPARE(width(), wide);
        editor()->undo();
        const QPointF edge = m_view->mapFromItem(part("maskFrame"), tool()->lines()[9] * scaling);
        const QPointF centre = m_view->mapFromItem(part("maskFrame"), middle() * scaling);
        drag(edge.toPoint(), (centre + (edge - centre) * 1.5).toPoint());
        QVERIFY(qAbs(width() / wide - 1.5) < 0.05);
        editor()->undo();
        drag(part("canvas")->mapToScene(QPointF(4, 4)).toPoint(), from);
        QVERIFY(apart(middle(), before) < 0.01);

        part("maskHandle0")->forceActiveFocus();
        QTest::keyPress(m_window.get(), Qt::Key_Right);
        QVERIFY(tool()->isReshaping());
        QTest::keyRelease(m_window.get(), Qt::Key_Right);
        QVERIFY(!tool()->isReshaping());
        QVERIFY(apart(middle(), before + QPointF(3, 0)) < 0.05);
        QTest::keyClick(m_window.get(), Qt::Key_Up, Qt::ShiftModifier);
        QVERIFY(apart(middle(), before + QPointF(3, -30)) < 0.05);
        part("maskHandle4")->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right, Qt::ShiftModifier);
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QCOMPARE(tool()->angle(), 14.0);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(tool()->chosen(), -1);
        QTest::keyClick(m_window.get(), Qt::Key_R);
        QCOMPARE(turned(*editor()), 90.0);
    }

    void aGradientIsHeldByItsLinesAndEnds()
    {
        show(photo(300, 200));
        // They lie on the photo, whatever is left of it.
        editor()->setRatio(PhotoEditor::Ratio::Square);
        editor()->turn(1);
        openMasks();
        tool()->add(MaskTool::Kind::Gradient);
        settleLayout();
        auto *frame = part("maskFrame");
        const qreal scaling = frame->width() / editor()->frame().width();
        const auto onScreen = [&](QPointF point) { return frame->mapToScene(point * scaling).toPoint(); };
        const QList<QPointF> before = tool()->grips();
        const QPointF way = before[2] - before[1];
        const QPointF across = QPointF(-way.y(), way.x()) / std::hypot(way.x(), way.y());
        const QPoint held = onScreen(before[1] + across * 40);
        drag(held, held + (way * scaling * 0.2).toPoint());
        const QList<QPointF> after = tool()->grips();
        QVERIFY(QLineF(after[1], before[1] + way * 0.2).length() < 1);
        QVERIFY(QLineF(after[2], before[2]).length() < 0.01);
        const QPoint middle = onScreen(after[0] + across * 40);
        drag(middle, middle + QPoint(20, 10));
        QVERIFY(QLineF(tool()->grips()[2], before[2] + QPointF(20, 10) / scaling).length() < 1);
        QCOMPARE(tool()->lineAt(before[2] + way * 2, 1), MaskTool::Grip::None);
    }

    void aBrushPaintsAndErases()
    {
        show(photo(300, 200));
        openMasks();
        QTest::keyClick(m_window.get(), Qt::Key_B);
        QVERIFY(tool()->begins() && tool()->isPainting() && part("brushControls")->isVisible());
        QCOMPARE(chips(), QStringList{u"Brush 1"_s});
        QVERIFY(!editor()->isUnsaved() && !part("paints")->isVisible());
        const QPoint middle = middleOf(part("brushLayer"));
        QTest::mouseMove(m_window.get(), middle);
        const qreal ring = part("ring")->width();
        QTest::keyClick(m_window.get(), Qt::Key_Period);
        QCOMPARE(tool()->brushSize(), 55.0);
        QVERIFY(part("ring")->width() > ring);

        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, middle);
        QTest::mouseMove(m_window.get(), middle + QPoint(40, 0));
        QVERIFY(tool()->isReshaping());
        QTRY_VERIFY(part("maskArea")->property("shown").toBool());
        QVERIFY(!editor()->isUnsaved());
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, middle + QPoint(40, 0));
        QVERIFY(!tool()->begins() && !tool()->isReshaping() && editor()->isUnsaved());
        QCOMPARE(tool()->chosen(), 0);
        QVERIFY(tool()->isPainting() && part("paints")->isVisible());

        const auto covered = [&] {
            const QImage picture = qobject_cast<MaskAreaLayer *>(part("maskArea"))->picture();
            return qAlpha(picture.pixel(picture.rect().center()));
        };
        QTRY_VERIFY(covered() > 100);
        QTest::keyClick(m_window.get(), Qt::Key_X);
        QVERIFY(tool()->isErasing());
        drag(middle - QPoint(30, 0), middle + QPoint(30, 0));
        QTRY_VERIFY(covered() < 50);
        editor()->undo();
        QTRY_VERIFY(covered() > 100);
        // Of an inverted one it erases what shows, too.
        tool()->invert();
        QTRY_VERIFY(covered() < 50);
        tool()->setErasing(false);
        drag(middle - QPoint(30, 0), middle + QPoint(30, 0));
        QTRY_VERIFY(covered() > 100);
        tool()->setErasing(true);
        drag(middle - QPoint(30, 0), middle + QPoint(30, 0));
        QTRY_VERIFY(covered() < 50);
        editor()->undo();
        editor()->undo();
        editor()->undo();
        QTRY_VERIFY(covered() > 100);
        // Without its first stroke it is to begin again, which paints whatever was chosen.
        editor()->undo();
        QVERIFY(tool()->begins() && !tool()->isErasing());
        tool()->choose(-1);
        QCOMPARE(chips(), QStringList());
    }

    void theBrushPaintsInAShapeWhenAskedTo()
    {
        show(photo(300, 200));
        openMasks();
        tool()->add(MaskTool::Kind::Circle);
        settleLayout();
        QVERIFY(part("maskFrame")->isVisible() && !part("brushLayer")->isVisible());
        QTest::keyClick(m_window.get(), Qt::Key_B);
        QVERIFY(!part("maskFrame")->isVisible() && part("brushLayer")->isVisible());
        const QPoint middle = middleOf(part("brushLayer"));
        drag(middle, middle + QPoint(20, 0));
        QCOMPARE(tool()->names().size(), 1);
        QCOMPARE(tool()->kind(), MaskTool::Kind::Circle);
        // Seen in none of the other parts, and gone with a comparison.
        QTest::keyPress(m_window.get(), Qt::Key_O);
        QVERIFY(!part("brushLayer")->isVisible() && !part("maskArea")->property("shown").toBool());
        QTest::qWait(400);
        QTest::keyRelease(m_window.get(), Qt::Key_O);
        QTRY_VERIFY(part("maskArea")->property("shown").toBool());
        open(Part::Light);
        QVERIFY(!part("brushLayer")->isVisible() && !part("maskArea")->property("shown").toBool());
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(tool()->names().size(), 1);
    }

    void aMaskHasItsOwnLightAndRange()
    {
        show(photo(300, 200));
        openMasks();
        tool()->add(MaskTool::Kind::Gradient);
        tool()->add(MaskTool::Kind::Circle);
        settleLayout();
        QVERIFY(tool()->showsArea());
        const auto given = [this](std::uint32_t mask, LightSetting setting) {
            return editor()->settings().mask_amount(mask, setting);
        };
        bringIntoView(part("maskAmount0"));
        find(part("maskAmount0"), u"slider"_s)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right, Qt::ShiftModifier);
        QCOMPARE(given(1, LightSetting::Exposure), 0.5);
        QCOMPARE(given(0, LightSetting::Exposure), 0.0);
        QCOMPARE(value(LightSetting::Exposure), 0.0);
        QVERIFY2(!tool()->showsArea(), "under it the change could not be seen");
        find(part("feather"), u"slider"_s)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right, Qt::ShiftModifier);
        QCOMPARE(tool()->feather(), 60.0);
        QVERIFY(!tool()->isReshaping());
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(tool()->feather(), 50.0);
        tool()->choose(0);
        QCOMPARE(find(part("maskAmount0"), u"slider"_s)->property("value").toReal(), 0.0);

        tool()->choose(1);
        auto *range = part("brightnessRange");
        bringIntoView(range);
        const auto at = [range](qreal place) {
            return range->mapToScene(QPointF(13 + place * (range->width() - 26), range->height() / 2)).toPoint();
        };
        drag(at(0), at(0.4));
        QVERIFY(qAbs(tool()->low() - 40) <= 2);
        QCOMPARE(tool()->high(), 100.0);
        QVERIFY(!tool()->isReshaping());
        find(range, u"second"_s)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Left, Qt::ShiftModifier);
        QCOMPARE(tool()->high(), 90.0);
        QCOMPARE(part("rangeText")->property("text").toString(), u"%1–90"_s.arg(tool()->low()));
        // Both ends come back at once, though each keeps from going beyond the other.
        editor()->settle();
        tool()->setRange(10, 20);
        tool()->setRange(60, 100);
        QCOMPARE(find(range, u"first"_s)->property("value").toReal(), 60.0);
        QCOMPARE(find(range, u"second"_s)->property("value").toReal(), 100.0);
        QTest::mouseDClick(m_window.get(), Qt::LeftButton, {}, at(0.8));
        QTRY_COMPARE(tool()->low(), 0.0);
    }

    void whatIsUndoneIsLetGoOf_data()
    {
        QTest::addColumn<QString>("held");
        QTest::newRow("handle") << u"maskHandle0"_s;
        QTest::newRow("line") << u"maskBody"_s;
        QTest::newRow("slider") << u"maskAmount0"_s;
        QTest::newRow("range") << u"brightnessRange"_s;
        QTest::newRow("brush") << u"brushLayer"_s;
    }

    void whatIsUndoneIsLetGoOf()
    {
        QFETCH(const QString, held);
        show(photo(300, 200));
        openMasks();
        tool()->add(MaskTool::Kind::Gradient);
        const QList<QPointF> lies = tool()->grips();
        tool()->add(MaskTool::Kind::Circle);
        tool()->setPainting(held == u"brushLayer"_s);
        settleLayout();
        QQuickItem *item = find(m_view, held);
        QVERIFY(item);
        if (held == u"maskAmount0"_s || held == u"brightnessRange"_s)
            bringIntoView(item);
        QPoint from = middleOf(item);
        if (held == u"maskAmount0"_s)
            from = middleOf(find(item, u"slider"_s));
        else if (held == u"brightnessRange"_s)
            from = middleOf(find(item, u"first"_s));
        else if (held == u"maskBody"_s)
            from += QPoint(26, 26);
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, from);
        // A range that was moved lets go by itself when undoing sets it back.
        if (held != u"brightnessRange"_s) {
            QTest::mouseMove(m_window.get(), from + QPoint(15, 0));
            QTest::mouseMove(m_window.get(), from + QPoint(25, 0));
            QVERIFY(tool()->isReshaping() || editor()->settings().mask_amount(1, LightSetting::Exposure) > 0);
        }
        // By a key, or by a finger on the button.
        while (tool()->names().size() > 1)
            editor()->undo();
        QTest::mouseMove(m_window.get(), from + QPoint(35, 0));
        QTest::mouseMove(m_window.get(), from + QPoint(45, 10));
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, from + QPoint(45, 10));
        QCOMPARE(chips(), QStringList{u"Gradient 1"_s});
        QCOMPARE(tool()->grips(), lies);
        QCOMPARE(tool()->low(), 0.0);
        QCOMPARE(editor()->settings().mask_amount(0, LightSetting::Exposure), 0.0);
        QVERIFY(!tool()->isReshaping());
        QVERIFY(editor()->canRedo());
    }

    void theHistoryTellsOfMasks()
    {
        show(photo(300, 200));
        editor()->mirror();
        openMasks();
        tool()->add(MaskTool::Kind::Circle);
        editor()->change([](elea::bridge::Editor &settings) { settings.set_mask_amount(0, LightSetting::Exposure, 1); });
        editor()->settle();
        tool()->invert();
        tool()->remove();
        openHistory();
        QCOMPARE(titles(), (QStringList{u"Circle 1 removed"_s, u"Circle 1 changed"_s, u"Circle 1: Exposure +1"_s,
                                        u"Circle 1 added"_s, u"Mirrored"_s, u"As it was opened"_s}));
        QVERIFY(!part("maskFrame")->isVisible());
    }

    void anOlderServerIsGivenNoMasks()
    {
        show(photo(300, 200));
        openMasks();
        QCOMPARE(part("parts")->property("count").toInt(), 6);
        QVERIFY(m_view->setProperty("masking", false));
        QCOMPARE(part("parts")->property("count").toInt(), 5);
    }

    void spotsAreSetChosenAndRemoved()
    {
        show(photo(300, 200));
        openRetouch();
        QVERIFY(part("spotControls")->isVisible() && !part("showSpots")->isVisible() && !part("removeSpot")->isVisible());
        setSpot(100, 100);
        QCOMPARE(spots()->chosen(), 0);
        QCOMPARE(spots()->notice(), SpotTool::Notice::Nothing);
        QVERIFY(!spots()->outline().isEmpty() && !spots()->sourceOutline().isEmpty());
        QVERIFY(part("showSpots")->isVisible() && part("removeSpot")->isVisible());
        const auto [scaling, from] = std::pair{spots()->scaling(), source(0)};
        const QRectF around = spots()->outline().first().boundingRect();
        m_view->setSize({700, 500});
        QTRY_VERIFY(spots()->scaling() < scaling);
        settleLayout();
        QVERIFY(QLineF(source(0), from).length() < 0.01);
        const qreal width = spots()->outline().first().boundingRect().width();
        QVERIFY2(qAbs(width / around.width() - spots()->scaling() / scaling) < 0.01, qPrintable(QString::number(width)));
        setSpot(20, 180);
        QCOMPARE(spots()->chosen(), 1);

        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(100, 100));
        QCOMPARE(spots()->chosen(), 0);
        QCOMPARE(spots()->marks().size(), 2);
        QVERIFY(!spots()->isSearching());
        click("removeSpot");
        QCOMPARE(spots()->marks().size(), 1);
        QCOMPARE(spots()->chosen(), -1);
        QTest::keyClick(m_window.get(), Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(spots()->marks().size(), 2);
        // Nothing is chosen that a key could remove.
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(spots()->marks().size(), 2);
        // A click beside the photo sets nothing.
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(100, 100) - QPoint(0, int(120 * spots()->scaling())));
        QVERIFY(!spots()->isSearching());
        openHistory();
        QCOMPARE(titles(), (QStringList{u"1 retouched spot(s) removed"_s, u"1 spot(s) retouched"_s, u"1 spot(s) retouched"_s, u"As it was opened"_s}));
        QVERIFY(!part("spotLayer")->isVisible());
    }

    void aStrokeIsOneSpotThatIsDraggedAsAWhole()
    {
        show(photo(300, 200));
        openRetouch();
        drag(at(60, 60), at(220, 70));
        QCOMPARE(spots()->searched().size(), 1);
        QTRY_COMPARE(spots()->marks().size(), 1);
        QVERIFY(spots()->searched().isEmpty());
        settleLayout();

        const QPointF before = source(0);
        drag(at(before.x(), before.y()), at(before.x() + 10, before.y() + 5));
        const QPointF moved = source(0) - before;
        QVERIFY2(std::hypot(moved.x() - 10, moved.y() - 5) < 1, qPrintable(u"%1, %2"_s.arg(moved.x()).arg(moved.y())));
        const QPointF place = spots()->marks().first().toMap().value(u"place"_s).toPointF() / spots()->scaling();
        QTRY_COMPARE(spots()->notice(), SpotTool::Notice::Nothing);
        settleLayout();

        drag(at(place.x(), place.y()), at(place.x(), place.y() + 60));
        QVERIFY(spots()->isSearching() && spots()->isChanging());
        QTRY_VERIFY(!spots()->isSearching());
        QCOMPARE(spots()->marks().size(), 1);
        const QPointF there = spots()->marks().first().toMap().value(u"place"_s).toPointF() / spots()->scaling();
        QVERIFY(qAbs(there.y() - place.y() - 60) < 2);
        editor()->undo();
        QVERIFY(source(0) != before);
        editor()->undo();
        QCOMPARE(source(0), before);
        editor()->undo();
        QVERIFY(spots()->marks().isEmpty() && editor()->isPlain());
    }

    void spotsAreReachedMovedAndRemovedByKeys()
    {
        show(photo(300, 200));
        openRetouch();
        setSpot(60, 60);
        setSpot(150, 60);
        setSpot(240, 60);
        part("spotMark0")->forceActiveFocus(Qt::TabFocusReason);
        QCOMPARE(spots()->chosen(), 0);
        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QVERIFY(part("spotMark1")->hasActiveFocus());
        QCOMPARE(spots()->chosen(), 1);
        const QPointF before = source(1);
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QVERIFY(qAbs(source(1).y() - before.y() - 0.6) < 0.01);
        QTest::keyClick(m_window.get(), Qt::Key_Up, Qt::ShiftModifier);
        QVERIFY(qAbs(source(1).y() - before.y() + 5.4) < 0.01);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(spots()->marks().size(), 2);
        QCOMPARE(spots()->chosen(), 1);
        QVERIFY(part("spotMark1")->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(spots()->chosen(), -1);
        QVERIFY(part("canvas")->hasActiveFocus());

        // Also without the focus on its mark.
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(60, 60));
        const QPointF first = source(0);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QVERIFY(source(0).x() > first.x());
        const qreal size = spots()->size();
        QTest::keyClick(m_window.get(), Qt::Key_Comma);
        QTRY_VERIFY(!spots()->isSearching());
        QVERIFY(qAbs(spots()->size() - (size - 5)) < 0.1);
    }

    void marksAreOutOfTheWay()
    {
        show(photo(300, 200));
        openRetouch();
        setSpot(150, 100);
        const QQuickItem *mark = part("spotMark0");
        QVERIFY(mark->isVisible() && mark->opacity() == 1 && part("spotOutline")->isVisible());
        click("showSpots");
        QCOMPARE(mark->opacity(), 0.0);
        QVERIFY(!part("spotOutline")->isVisible());
        click("showSpots");
        QCOMPARE(mark->opacity(), 1.0);

        // Under the outline of the spot one sees how large it is.
        spots()->resize(80);
        QVERIFY(!mark->isVisible() && part("spotOutline")->isVisible() && !part("spotSource")->isVisible());
        spots()->settleSize();
        QTRY_VERIFY(!spots()->isSearching());
        QVERIFY(mark->isVisible());
        QVERIFY(qAbs(spots()->size() - 80) < 0.1);

        // It lasts beyond the moment in which the photo is there without them.
        compare();
        QTRY_VERIFY(!hasSpotsInIt());
        QVERIFY(!part("spotLayer")->isVisible());
        QVERIFY(editor()->isUnretouched() && !part("picture")->property("uncoloured").toBool());
        QCOMPARE(part("originalNote")->property("text").toString(), u"Without the retouching"_s);
        compare();
        QTRY_VERIFY(hasSpotsInIt());
        QVERIFY(part("spotLayer")->isVisible() && !editor()->isUnretouched());
        open(Part::Light);
        QVERIFY(!part("spotLayer")->isVisible());
    }

    void whatIsLookedForIsTakenBackAndWaitedFor()
    {
        show(photo(300, 200));
        openRetouch();
        QSignalSpy closed(m_view, SIGNAL(closed()));
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        {
            const HeldWorkers held(*m_library);
            QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(60, 60));
            QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(200, 60));
            QCOMPARE(spots()->searched().size(), 2);
            QVERIFY(part("undo")->isEnabled() && !editor()->canUndo());
            click("undo");
            QCOMPARE(spots()->searched().size(), 1);
            QTest::keyClick(m_window.get(), Qt::Key_Escape);
            QCOMPARE(closed.count(), 0);
            auto *dialog = m_view->findChild<QObject *>(u"discardDialog"_s);
            QVERIFY(QMetaObject::invokeMethod(dialog, "reject"));
            QTRY_VERIFY(!dialog->property("visible").toBool());

            click("save");
            QCOMPARE(failed.count(), 0);
            QVERIFY(!part("save")->isEnabled());
        }
        // No server takes it here.
        QTRY_COMPARE(failed.count(), 1);
        QCOMPARE(spots()->marks().size(), 1);
        QVERIFY(part("save")->isEnabled());
    }

    void saysWhatDoesNotFit()
    {
        show(patterned());
        openRetouch();
        QCOMPARE(part("spotAbout")->property("text").toString(), u"Click a blemish or draw along a cable."_s);
        spots()->setShowsMarks(false);
        spots()->setCopies(true);
        spots()->resize(100);
        spots()->settleSize();
        setSpot(150, 100);
        QCOMPARE(spots()->notice(), SpotTool::Notice::Poor);
        QVERIFY(part("spotAbout")->property("text").toString().startsWith(u"May not quite fit."_s));
        QVERIFY(spots()->showsMarks());

        // All of the photo: nothing is left to show there.
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, at(5, 5));
        for (int row = 0; row < 8; ++row) {
            const int y = 5 + row * 27;
            QTest::mouseMove(m_window.get(), at(row % 2 ? 295 : 5, y));
            QTest::mouseMove(m_window.get(), at(row % 2 ? 5 : 295, y));
        }
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, at(5, 194));
        click("save");
        QTRY_COMPARE(spots()->notice(), SpotTool::Notice::NoPatch);
        QVERIFY(part("spotAbout")->property("text").toString().startsWith(u"Nothing in the photo"_s));
        QCOMPARE(spots()->marks().size(), 1);
        // It stays open to say so.
        QVERIFY(part("save")->isEnabled() && editor()->isUnsaved());
        spots()->choose(0);
        QCOMPARE(spots()->notice(), SpotTool::Notice::Nothing);
    }

    void anOlderServerIsGivenNoSpots()
    {
        show(photo(300, 200));
        openRetouch();
        QCOMPARE(part("parts")->property("count").toInt(), 7);
        const auto *tabs = part("parts");
        QVERIFY(tabs->implicitWidth() <= tabs->parentItem()->width());
        QVERIFY(m_view->setProperty("retouching", false));
        QCOMPARE(part("parts")->property("count").toInt(), 6);
    }

    void redEyesAreCorrectedChosenAndMoved()
    {
        show(redEyes());
        openEyes();
        QVERIFY(part("eyeLayer")->isVisible() && !part("spotLayer")->isVisible() && !part("spotSize")->isVisible());
        QVERIFY(!part("showSpots")->isVisible() && !part("removeSpot")->isVisible());
        const auto before = editor()->darkroom()->photo();
        setEye(305, 395);
        QCOMPARE(eyes()->chosen(), 0);
        QCOMPARE(eyes()->notice(), EyeTool::Notice::Nothing);
        QVERIFY(part("showSpots")->isVisible() && part("removeSpot")->isVisible());
        QTRY_VERIFY(editor()->darkroom()->photo() != before);
        const QColor pupil = editor()->darkroom()->photo()->healed.pixelColor(60, 80);
        QVERIFY2(pupil.red() < 80 && pupil.red() - pupil.green() < 20, qPrintable(pupil.name()));
        const QVariantMap ring = eyes()->marks().first().toMap();
        QVERIFY(QLineF(ring.value(u"place"_s).toPointF() / eyes()->scaling(), QPointF(300, 400)).length() < 6);
        QVERIFY(ring.value(u"reach"_s).toReal() > 30 * eyes()->scaling());

        // A click on its ring chooses it, and a drag has the next pupil corrected in its place.
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(310, 410));
        QVERIFY(!eyes()->isSearching());
        drag(at(300, 400), at(705, 395));
        QTRY_VERIFY(!eyes()->isSearching());
        QCOMPARE(eyes()->marks().size(), 1);
        QVERIFY(qAbs(eyes()->marks().first().toMap().value(u"place"_s).toPointF().x() / eyes()->scaling() - 700) < 6);
        // Where there is none it stays.
        drag(at(700, 400), at(700, 800));
        QTRY_COMPARE(eyes()->notice(), EyeTool::Notice::NoPupil);
        QVERIFY(qAbs(eyes()->marks().first().toMap().value(u"place"_s).toPointF().x() / eyes()->scaling() - 700) < 6);

        setEye(300, 400);
        QCOMPARE(eyes()->chosen(), 1);
        click("removeSpot");
        QCOMPARE(eyes()->marks().size(), 1);
        openHistory();
        QCOMPARE(titles(), (QStringList{u"Correction of 1 red eye(s) removed"_s, u"1 red eye(s) corrected"_s,
                                        u"Correction of a red eye changed"_s, u"1 red eye(s) corrected"_s,
                                        u"As it was opened"_s}));
        QVERIFY(!part("eyeLayer")->isVisible());
    }

    void redEyesAreReachedAndTakenBackByKeys()
    {
        show(redEyes());
        openEyes();
        setEye(300, 400);
        setEye(700, 400);
        part("eyeMark0")->forceActiveFocus(Qt::TabFocusReason);
        QCOMPARE(eyes()->chosen(), 0);
        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QVERIFY(part("eyeMark1")->hasActiveFocus());
        QCOMPARE(eyes()->chosen(), 1);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(eyes()->marks().size(), 1);
        QVERIFY(part("canvas")->hasActiveFocus());
        // Nothing is chosen that a key could remove, and then something is without the focus on its mark.
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(eyes()->marks().size(), 1);
        eyes()->choose(0);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QVERIFY(eyes()->marks().isEmpty() && editor()->isPlain());
    }

    void aSmallRedEyeIsLookedForInTheFile()
    {
        show(redEyes());
        openEyes();
        auto *file = m_view->findChild<FullPicture *>(u"eyePicture"_s);
        QStringList said;
        const auto comes = connect(file, &FullPicture::changed, this, [&] {
            if (file->status() != FullPicture::Status::Loading)
                return;
            QMetaObject::invokeMethod(
                this, [&] {
                    said.append(part("spotAbout")->property("text").toString());
                    file->setImage(redEyed(1500));
                },
                Qt::QueuedConnection);
        });
        setEye(1200, 400);
        QCOMPARE(said, QStringList(u"Looking at the photo in full size …"_s));
        const QVariantMap ring = eyes()->marks().first().toMap();
        QVERIFY(QLineF(ring.value(u"place"_s).toPointF() / eyes()->scaling(), QPointF(1200, 400)).length() < 1.5);
        // It stays for the next one, until something else is done.
        QCOMPARE(file->status(), FullPicture::Status::Ready);
        click("heals");
        QCOMPARE(file->status(), FullPicture::Status::None);
        disconnect(comes);

        // Without one the preview has to do: nobody is signed in here.
        click("eyes");
        editor()->undo();
        setEye(1200, 400);
        QCOMPARE(eyes()->notice(), EyeTool::Notice::Nothing);
        QVERIFY(qAbs(eyes()->marks().first().toMap().value(u"place"_s).toPointF().x() / eyes()->scaling() - 1200) < 6);
    }

    void whatIsNoRedEyeIsSaidAndSearchesAreWaitedFor()
    {
        show(redEyes());
        openEyes();
        QCOMPARE(part("spotAbout")->property("text").toString(), u"Click a red pupil."_s);
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        {
            const HeldWorkers held(*m_library);
            QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(300, 400));
            QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(700, 800));
            QCOMPARE(eyes()->searched().size(), 2);
            QVERIFY(part("undo")->isEnabled() && !editor()->canUndo());
            click("save");
            QVERIFY(!part("save")->isEnabled());
        }
        QTRY_COMPARE(eyes()->notice(), EyeTool::Notice::NoPupil);
        QCOMPARE(part("spotAbout")->property("text").toString(), u"No red pupil found there. Click right on the pupil."_s);
        // It stays open to say so.
        QTest::qWait(50);
        QCOMPARE(failed.count(), 0);
        QVERIFY(part("save")->isEnabled() && editor()->isUnsaved());
        QCOMPARE(eyes()->marks().size(), 1);
        {
            const HeldWorkers held(*m_library);
            QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(700, 400));
            QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(700, 800));
            click("undo");
            QCOMPARE(eyes()->searched().size(), 1);
            click("save");
        }
        // No server takes it here.
        QTRY_COMPARE(failed.count(), 1);
        QCOMPARE(eyes()->marks().size(), 2);
    }

    void eyesAndSpotsStandBesideEachOther()
    {
        show(redEyes());
        openEyes();
        setEye(300, 400);
        click("showSpots");
        QCOMPARE(part("eyeMark0")->opacity(), 0.0);
        click("showSpots");
        QCOMPARE(part("eyeMark0")->opacity(), 1.0);
        compare();
        QVERIFY(!part("eyeLayer")->isVisible() && editor()->isUnretouched());
        compare();
        click("copies");
        QVERIFY(part("spotLayer")->isVisible() && !part("eyeLayer")->isVisible() && spots()->copies());
        setSpot(900, 800);
        QCOMPARE(spots()->chosen(), 0);
        // The spot stays a copy when a click corrects an eye and then heals.
        click("eyes");
        QCOMPARE(eyes()->marks().size(), 1);
        QCOMPARE(spots()->chosen(), -1);
        click("heals");
        spots()->choose(0);
        QVERIFY(spots()->copies());

        QVERIFY(m_view->setProperty("eyes", false));
        QVERIFY(!part("eyes")->isVisible() && part("heals")->isVisible());
    }

    void theHistoryGoesToEveryStateThereWas()
    {
        show(photo(300, 200));
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::EvenLight, 0, 30); });
        editor()->settle();
        editor()->turn(1);
        choose("showHistory");
        auto *history = m_view->findChild<EditHistory *>(u"history"_s);
        QVERIFY(part("historyPanel")->isVisible() && !part("parts")->isVisible());
        // Here the photo is known to no server.
        QTRY_VERIFY(!history->isLoading());
        QVERIFY(part("historyProblem")->isVisible());
        QCOMPARE(titles(), (QStringList{u"Turned"_s, u"Even light +30"_s, u"As it was opened"_s}));
        settleLayout();
        QVERIFY(part("state0")->property("current").toBool());

        history->setResult(twoEdits());
        QVERIFY(!part("historyProblem")->isVisible());
        QCOMPARE(titles(), (QStringList{u"Turned"_s, u"Even light +30"_s, u"Undone"_s, u"Exposure +1, Contrast -10"_s, u"Original"_s}));
        const auto detail = [&](int row) { return history->data(history->index(row), EditHistory::DetailRole).toString(); };
        QVERIFY(detail(3).startsWith(u"Anna · "_s) && detail(3).endsWith(u"undone since"_s));
        QVERIFY(detail(2).startsWith(u"Somebody who has left"_s));
        QTRY_VERIFY(!history->data(history->index(4), EditHistory::PictureRole).value<QImage>().isNull());

        // The photo as it was opened is that of the last edit, not a step more.
        settleLayout();
        click("state2");
        QVERIFY(editor()->isPlain() && !editor()->canUndo() && !editor()->isUnsaved());
        QVERIFY(part("state2")->property("current").toBool() && !part("state0")->property("current").toBool());

        click("steps", part("state3"));
        QCOMPARE(titles().mid(3), (QStringList{u"Exposure +1, Contrast -10"_s, u"Contrast -10"_s, u"Exposure +1"_s, u"Original"_s}));
        settleLayout();
        click("state5");
        QCOMPARE(value(LightSetting::Exposure), 1.0);
        QCOMPARE(value(LightSetting::Contrast), 0.0);
        QCOMPARE(titles().mid(0, 4), (QStringList{u"Exposure +1"_s, u"Reset"_s, u"Turned"_s, u"Even light +30"_s}));
        settleLayout();
        QVERIFY(part("state0")->property("current").toBool() && editor()->canUndo());
        editor()->undo();
        QVERIFY(editor()->isPlain());
    }

    void theHistoryIsReachedByKeys()
    {
        show(photo(300, 200));
        editor()->mirror();
        QTest::keyClick(m_window.get(), Qt::Key_H);
        auto *history = m_view->findChild<EditHistory *>(u"history"_s);
        QTRY_VERIFY(!history->isLoading());
        history->setResult(twoEdits());
        settleLayout();
        QVERIFY(part("state0")->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QCOMPARE(history->rowCount(), 6);
        QVERIFY(part("state2")->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QVERIFY(find(part("state2"), u"steps"_s)->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(history->rowCount(), 4);
        QTest::keyClick(m_window.get(), Qt::Key_Backtab, Qt::ShiftModifier);
        QVERIFY(part("state2")->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Backtab, Qt::ShiftModifier);
        QVERIFY(part("closeHistory")->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QVERIFY(part("state2")->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(value(LightSetting::Contrast), -10.0);
        QVERIFY(!isMirrored(*editor()));
        // It has moved down by the step this was, and keeps the focus.
        QVERIFY(part("state3")->hasActiveFocus());

        QTest::keyClick(m_window.get(), Qt::Key_H);
        QVERIFY(!part("historyPanel")->isVisible() && part("parts")->isVisible());
        QTest::keyClick(m_window.get(), Qt::Key_R);
        QCOMPARE(turned(*editor()), 90.0);
    }

    void statesOfTheHistoryAreNamed()
    {
        show(photo(300, 200));
        openHistory();
        auto *history = m_view->findChild<EditHistory *>(u"history"_s);
        history->setResult(twoEdits());
        const auto of = [&](int row, int role) { return history->data(history->index(row), role); };
        // Its server keeps no versions.
        settleLayout();
        QVERIFY(!find(part("state1"), u"keep"_s)->isVisible());

        const QByteArray both = editOf(R"("exposure":1,"contrast":-10)");
        const QByteArray kept = R"([{"name":"Flat","edit":)" + both + R"(,"style":null}])";
        versions()->setStates(statesOf("", kept));
        QCOMPARE(titles(), (QStringList{u"Undone"_s, u"Flat"_s, u"Original"_s}));
        QCOMPARE(of(1, EditHistory::KeptAsRole).toString(), u"Flat"_s);
        QVERIFY(of(1, EditHistory::DetailRole).toString().startsWith(u"Exposure +1, Contrast -10 · Anna"_s));
        QVERIFY(of(1, EditHistory::KeepableRole).toBool());
        // The original needs no name.
        QVERIFY(!of(0, EditHistory::KeepableRole).toBool() && !of(2, EditHistory::KeepableRole).toBool());
        settleLayout();
        QVERIFY(find(part("state1"), u"keep"_s)->isVisible() && !find(part("state0"), u"keep"_s)->isVisible());

        versions()->setStates(statesOf("", "[]"));
        QCOMPARE(titles().at(1), u"Exposure +1, Contrast -10"_s);
        QCOMPARE(history->suggestedName(1), u"Version 1"_s);
        QVERIFY(history->suggestedName(0).isEmpty() && history->suggestedName(9).isEmpty());
        settleLayout();
        click("keep", part("state1"));
        const auto *dialog = m_view->findChild<QObject *>(u"keepVersionDialog"_s);
        QTRY_VERIFY(dialog && dialog->property("opened").toBool());
        QCOMPARE(dialog->property("entered").toString(), u"Version 1"_s);
        // Here the photo is known to no server.
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(failed.count(), 1);
    }

    void savesUnderANameAndKeepsWhatWasThere()
    {
        show(photo(300, 200));
        QVERIFY(!m_view->findChild<QQuickItem *>(u"saveVersion"_s)->isVisible());
        QVERIFY(m_view->setProperty("naming", true));
        QCOMPARE(saveAs(), u"The photo already is as it was."_s);

        const QByteArray bright = editOf(R"("exposure":1)");
        versions()->setStates(statesOf(bright, R"([{"name":"Dark","edit":)" + editOf(R"("exposure":-1)") + R"(,"style":null}])"));
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Contrast, 0, 30); });
        editor()->settle();
        QCOMPARE(saveAs(), QString());
        const auto *dialog = m_view->findChild<QObject *>(u"saveVersionDialog"_s);
        QTRY_VERIFY(dialog && dialog->property("opened").toBool());
        // The first number is for what the photo has shown so far.
        QCOMPARE(dialog->property("entered").toString(), u"Version 2"_s);
        QCOMPARE(dialog->property("outcome").toString(), u"What the photo has shown so far is kept as “Version 1”."_s);
        dialog->findChild<QObject *>(u"name"_s)->setProperty("text", u"Dark"_s);
        QVERIFY(dialog->property("outcome").toString().startsWith(u"“Dark” then stands for this."_s));
        QVERIFY(dialog->property("outcome").toString().endsWith(u"kept as “Version 1”."_s));

        // Nothing is lost when that fails.
        QSignalSpy closed(m_view, SIGNAL(closed()));
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_COMPARE(failed.count(), 1);
        QVERIFY(closed.isEmpty() && editor()->canUndo());
        QTRY_VERIFY(!dialog->property("visible").toBool());

        // What it would become has a name already.
        versions()->setStates(statesOf("", R"([{"name":"Flat","edit":)" + editOf(R"("contrast":30)") + R"(,"style":null}])"));
        QCOMPARE(saveAs(), QString());
        QTRY_VERIFY(dialog->property("opened").toBool());
        QCOMPARE(dialog->property("entered").toString(), u"Flat"_s);
        QCOMPARE(dialog->property("outcome").toString(), QString());
    }

    void aPresetThatCannotBeSavedStaysInTheDialog()
    {
        show(photo(300, 200));
        open(Part::Looks);
        QVERIFY(!part("savePreset")->isEnabled());
        editor()->change([](elea::bridge::Editor &editor) { editor.set_amount(LightSetting::Exposure, 0, 1); });
        QVERIFY(part("savePreset")->isEnabled());
        auto *dialog = m_view->findChild<QObject *>(u"savePresetDialog"_s);
        const auto field = [&](const char *name) { return dialog->findChild<QQuickItem *>(QString::fromLatin1(name)); };
        click("savePreset");
        QTRY_VERIFY(dialog->property("opened").toBool());
        QVERIFY(field("presetName")->hasActiveFocus());
        QVERIFY2(field("presetWhole")->property("checked").toBool() && !field("presetWhole")->isEnabled(), "there is nothing else");
        QVERIFY(!field("presetNewGroup")->isVisible());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QVERIFY2(!dialog->property("busy").toBool(), "it has no name");
        for (const char letter : {'M', 'i', 'n', 'e'})
            QTest::keyClick(m_window.get(), letter);
        QVERIFY(dialog->property("acceptable").toBool());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QVERIFY(dialog->property("busy").toBool());
        QTRY_VERIFY(!dialog->property("busy").toBool());
        QVERIFY(dialog->property("opened").toBool());
        QTRY_VERIFY(field("presetProblem")->isVisible());

        field("presetGroup")->setProperty("currentIndex", 1);
        QVERIFY(field("presetNewGroup")->isVisible());
        QVERIFY2(!dialog->property("acceptable").toBool(), "the group has no name");
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!dialog->property("visible").toBool());
        QVERIFY2(m_view->isVisible() && editor()->isUnsaved(), "only the dialog is closed");

        editor()->change([](elea::bridge::Editor &editor) { editor.set_amount(LightSetting::Contrast, 0, 10); });
        click("savePreset");
        QTRY_VERIFY(dialog->property("opened").toBool());
        QVERIFY(!field("presetWhole")->property("checked").toBool() && field("presetWhole")->isEnabled());
        QVERIFY(!field("presetProblem")->isVisible());
    }

    void whatANewerVersionDidToLightAndColourIsToldAndInNoPreset()
    {
        show(photo(300, 200));
        open(Part::Looks);
        QVERIFY(!part("laterColour")->isVisible());
        const QByteArray later = R"([{"id":1,"action":"edited","author":null,"createdAt":"2026-12-01T10:00:00Z","edit":)"
            + editOf(R"("haze":3)") + R"(,"steps":[],"undone":false}])";
        const auto history = elea::bridge::history_of({later.constData(), size_t(later.size())}, 300, 200);
        const auto stage = history->stage_of(0, -1);
        editor()->change([&](elea::bridge::Editor &editor) { editor.go_back_to(*stage); });
        QVERIFY(part("laterColour")->isVisible());
        QVERIFY(part("savePreset")->isEnabled());
        click("savePreset");
        QVERIFY(!m_view->findChild<QObject *>(u"savePresetDialog"_s)->property("visible").toBool());
        QVERIFY(part("originalNote")->property("text").toString().startsWith(u"Not saved: a newer version"_s));

        open(Part::Crop);
        QVERIFY2(!part("laterColour")->isVisible(), "it is not about the crop");
        open(Part::Light);
        QVERIFY(part("laterColour")->isVisible());
        editor()->undo();
        QVERIFY(!part("laterColour")->isVisible());
    }

    void partsAreReachedByKeys()
    {
        show(photo(3000, 2000));
        QVERIFY(part("lookControls")->isVisible() && part("histogram")->isVisible());
        QVERIFY(!part("cropFrame")->isVisible());
        auto *tabs = part("parts");
        tabs->property("currentItem").value<QQuickItem *>()->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QVERIFY(part("cropControls")->isVisible() && part("cropFrame")->isVisible());
        QVERIFY(!part("histogram")->isVisible());
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QVERIFY(part("lightControls")->isVisible() && part("histogram")->isVisible());
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QVERIFY(part("colourControls")->isVisible());
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QVERIFY(part("lookControls")->isVisible() && !part("cropFrame")->isVisible());
    }

    void thePerspectiveIsBehindItsIconForAServerThatDrawsIt()
    {
        show(photo(3000, 2000));
        QVERIFY(m_view->setProperty("tilting", false));
        open(Part::Crop);
        QVERIFY(!part("perspective")->isVisible());
        QVERIFY(m_view->setProperty("tilting", true));
        settleLayout();
        QVERIFY(part("perspective")->isVisible() && !amount(Setting::TiltVertical)->isVisible());
        click("perspective");
        settleLayout();
        for (const auto &[shown, setting] : {std::pair{Setting::TiltVertical, LightSetting::TiltVertical},
                                             std::pair{Setting::TiltHorizontal, LightSetting::TiltHorizontal}}) {
            QVERIFY(amount(shown)->isVisible());
            find(amount(shown), u"slider"_s)->forceActiveFocus();
            QTest::keyClick(m_window.get(), Qt::Key_Right, Qt::ShiftModifier);
            QCOMPARE(value(setting), 10.0);
        }
        QVERIFY(editor()->crop().width() < 3000 && editor()->isUnsaved());
        // As the photo is seen, whichever way it lies.
        editor()->turn(1);
        QCOMPARE(value(LightSetting::TiltVertical), 10.0);
        QCOMPARE(value(LightSetting::TiltHorizontal), -10.0);
        find(amount(Setting::TiltHorizontal), u"slider"_s)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(value(LightSetting::TiltHorizontal), 0.0);
        find(amount(Setting::TiltVertical), u"slider"_s)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(editor()->crop(), QRectF(0, 0, 2000, 3000));

        // Another server while it is open.
        QVERIFY(m_view->setProperty("tilting", false));
        settleLayout();
        QVERIFY(!part("perspective")->isVisible() && !amount(Setting::TiltVertical)->isVisible());
    }

    void aPhotoIsLevelledByItsLines()
    {
        const auto note = [this] { return part("originalNote")->property("text").toString(); };
        show(bars());
        QVERIFY(m_view->setProperty("tilting", true));
        open(Part::Crop);
        click("level");
        const double straightened = editor()->straightened();
        const double tilted = value(LightSetting::TiltVertical);
        QVERIFY2(std::abs(straightened) > 0.5 && std::abs(tilted) > 5, qPrintable(QString::number(tilted)));
        QVERIFY(note().isEmpty());
        QTest::keyClick(m_window.get(), Qt::Key_A);
        QCOMPARE(note(), u"Already straight"_s);
        QCOMPARE(editor()->straightened(), straightened);
        editor()->undo();
        QVERIFY(editor()->isPlain() && !editor()->canUndo());

        QVERIFY(m_view->setProperty("tilting", false));
        QTest::keyClick(m_window.get(), Qt::Key_A);
        QVERIFY(std::abs(editor()->straightened()) > 0.5);
        QCOMPARE(value(LightSetting::TiltVertical), 0.0);
    }

    void whatShouldBeGreyIsPickedFromThePhoto()
    {
        const auto note = [this] { return part("originalNote")->property("text").toString(); };
        const auto picks = [this] { return m_view->property("picking").toBool(); };
        // In parts of the photo.
        const auto pick = [this](qreal x, qreal y) {
            const QQuickItem *layer = part("pickedPhoto");
            const QPointF at(x * layer->width(), y * layer->height());
            QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, layer->mapToScene(at).toPoint());
        };
        show(lamplit());
        open(Part::Colour);
        QVERIFY(!part("pickedPhoto")->isVisible() && note().isEmpty());
        click("pickWhite");
        QVERIFY(picks());
        QCOMPARE(note(), u"Click something that should be grey."_s);
        for (const auto &[x, reason] : {std::pair{0.375, u"Too colourful there. Try something grey or white."_s},
                                        std::pair{0.625, u"Too bright there: its colour is lost. Try somewhere darker."_s},
                                        std::pair{0.875, u"Too dark there to tell its colour. Try somewhere brighter."_s}}) {
            pick(x, 0.5);
            QCOMPARE(note(), reason);
            QVERIFY(picks() && editor()->isPlain());
        }
        pick(0.125, 0.5);
        const double temperature = value(LightSetting::Temperature);
        const double tint = value(LightSetting::Tint);
        QVERIFY2(temperature < -20, qPrintable(QString::number(temperature)));
        QVERIFY(!picks() && note().isEmpty() && !part("pickedPhoto")->isVisible());
        editor()->undo();
        QVERIFY(editor()->isPlain() && !editor()->canUndo());

        // The same place in a photo that lies otherwise and is cropped.
        editor()->turn(1);
        editor()->setRatio(PhotoEditor::Ratio::Square);
        QTest::keyClick(m_window.get(), Qt::Key_W);
        settleLayout();
        pick(0.5, 0.02);
        QCOMPARE(value(LightSetting::Temperature), temperature);
        QCOMPARE(value(LightSetting::Tint), tint);
    }

    void pickingWhatIsGreyEndsByKeysAndElsewhere()
    {
        show(lamplit());
        open(Part::Crop);
        const auto picks = [this] { return m_view->property("picking").toBool(); };
        QSignalSpy closed(m_view, SIGNAL(closed()));
        QTest::keyClick(m_window.get(), Qt::Key_W);
        QVERIFY(picks());
        QCOMPARE(m_view->property("part").toInt(), int(Part::Colour));
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(part("pickedPhoto")));
        const auto note = [this] { return part("originalNote")->property("text").toString(); };
        QVERIFY(picks() && note() != u"Click something that should be grey."_s);
        QTest::keyClick(m_window.get(), Qt::Key_W);
        QVERIFY(!picks() && note().isEmpty());
        QTest::keyClick(m_window.get(), Qt::Key_W);
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QVERIFY(!picks() && closed.isEmpty());
        QTest::keyClick(m_window.get(), Qt::Key_W);
        open(Part::Light);
        QVERIFY(!picks());
        QTest::keyClick(m_window.get(), Qt::Key_W);
        QTest::keyClick(m_window.get(), Qt::Key_H);
        QVERIFY(!picks() && m_view->property("historyShown").toBool());
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QCOMPARE(closed.count(), 1);
    }

    void aMaskIsLeftInAColourOfThePhoto()
    {
        const auto note = [this] { return part("originalNote")->property("text").toString(); };
        const auto picks = [this] { return m_view->property("tinting").toBool(); };
        const auto pickAt = [this](qreal x) {
            const QQuickItem *layer = part("pickedPhoto");
            const QPointF at(x * layer->width(), layer->height() / 2);
            QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, layer->mapToScene(at).toPoint());
        };
        show(lamplit());
        openMasks();
        const auto *masks = tool();
        pick("addMask", "addMaskMenu", "addCircle");
        QVERIFY2(!part("pickTint")->isVisible(), "an older server refuses it");
        QVERIFY(m_view->setProperty("maskColours", true));
        settleLayout();
        QVERIFY(!part("tintControls")->isVisible());
        tool()->setShowsArea(false);
        click("pickTint");
        QVERIFY(picks() && !part("maskFrame")->isVisible() && !part("maskArea")->isVisible());
        QCOMPARE(note(), u"Click the colour in the photo that the mask is to be left in."_s);
        pickAt(0.875);
        QCOMPARE(note(), u"Too dark there to tell its colour. Try somewhere brighter."_s);
        QVERIFY(picks() && !masks->hasColour());

        pickAt(0.375);
        QVERIFY(!picks() && note().isEmpty() && masks->hasColour());
        QVERIFY(part("maskFrame")->isVisible() && part("tintControls")->isVisible() && masks->showsArea());
        const QColor colour = masks->colour();
        QVERIFY2(colour.saturation() > 100, qPrintable(colour.name()));
        QCOMPARE(masks->tolerance(), masks->usualTolerance());

        // As one step, also with keys.
        auto *slider = find(part("tolerance"), u"slider"_s);
        slider->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right, Qt::ShiftModifier);
        QCOMPARE(masks->tolerance(), masks->usualTolerance() + 10);
        QVERIFY(!masks->isReshaping());
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(masks->tolerance(), masks->usualTolerance());
        QVERIFY2(!part("tintSides")->isVisible(), "an older server refuses it");
        QVERIFY(m_view->setProperty("maskShapes", true));
        settleLayout();
        click("but", part("tintSides"));
        QVERIFY(masks->isButColour());
        editor()->undo();
        QVERIFY(!masks->isButColour());
        settleLayout();
        click("clearTint");
        QVERIFY(!masks->hasColour() && !part("tintControls")->isVisible());
        editor()->undo();
        QCOMPARE(masks->colour(), colour);

        // Beyond the mask that it was for, nothing is picked any more.
        click("pickTint");
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QVERIFY(!picks());
        click("pickTint");
        pick("addMask", "addMaskMenu", "addGradient");
        QVERIFY(!picks() && !masks->hasColour());
        click("pickTint");
        open(Part::Light);
        QVERIFY(!picks());
    }

    void aDragOverThePhotoChangesTheColourItBeginsOn()
    {
        const auto note = [this] { return part("originalNote")->property("text").toString(); };
        const auto aims = [this] { return m_view->property("aiming").toBool(); };
        const auto place = [this](qreal x, int up = 0) {
            const QQuickItem *layer = part("aimedPhoto");
            return layer->mapToScene({x * layer->width(), layer->height() / 2}).toPoint() - QPoint(0, up);
        };
        const auto pull = [&](qreal x, int steps) {
            QTest::mousePress(m_window.get(), Qt::LeftButton, {}, place(x));
            QTest::mouseMove(m_window.get(), place(x, steps));
            QTest::mouseMove(m_window.get(), place(x, 2 * steps));
            QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, place(x, 2 * steps));
        };
        show(lamplit());
        open(Part::Colour);
        open("ranges");
        settleLayout();
        QVERIFY(!part("aimedPhoto")->isVisible() && !part("part1")->isVisible());
        click("aim", part("ranges"));
        QVERIFY(aims() && part("part1")->property("chosen").toBool());
        QCOMPARE(note(), u"Drag a colour in the photo up or down."_s);

        // Of the lamp's light: more orange than yellow, which goes along.
        pull(0.125, 0);
        QVERIFY(editor()->isPlain() && !editor()->canUndo());
        QCOMPARE(note(), u"Orange, Yellow"_s);
        QVERIFY(part("range1")->property("chosen").toBool());
        pull(0.375, -30);
        QCOMPARE(note(), u"Red"_s);
        QVERIFY(part("range0")->property("chosen").toBool());
        QCOMPARE(value(LightSetting::RangeSaturation), -30.0);
        settleLayout();
        click("part2");
        pull(0.125, 20);
        QCOMPARE(value(LightSetting::RangeLuminance, 1), 20.0);
        QVERIFY(value(LightSetting::RangeLuminance, 2) > 0 && value(LightSetting::RangeLuminance, 2) < 20);
        QCOMPARE(value(LightSetting::RangeSaturation), -30.0);
        pull(0.625, 20);
        QCOMPARE(note(), u"There is too little colour there."_s);
        editor()->undo();
        editor()->undo();
        QVERIFY(editor()->isPlain() && !editor()->canUndo() && aims());

        // What is undone meanwhile is no longer held.
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, place(0.375));
        QTest::mouseMove(m_window.get(), place(0.375, 20));
        editor()->undo();
        QTest::mouseMove(m_window.get(), place(0.375, 40));
        QVERIFY(editor()->isPlain());
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, place(0.375, 40));

        click("pickWhite");
        QVERIFY(!aims() && m_view->property("picking").toBool());
        click("aim", part("ranges"));
        QVERIFY(aims() && !m_view->property("picking").toBool());
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QVERIFY(!aims() && note().isEmpty());
        click("aim", part("ranges"));
        open(Part::Light);
        QVERIFY(!aims());
    }

    void aPhotoWithoutLinesStaysAsItIs()
    {
        show(photo(3000, 2000));
        editor()->straighten(5);
        open(Part::Crop);
        click("level");
        QCOMPARE(part("originalNote")->property("text").toString(), u"Found nothing to straighten"_s);
        QCOMPARE(editor()->straightened(), 5.0);
    }

    void theMenuLeadsBackToTheOriginal()
    {
        show(photo(3000, 2000));
        auto *reset = m_view->findChild<QQuickItem *>(u"reset"_s);
        QVERIFY(reset && !reset->isEnabled());
        editor()->mirror();
        part("more")->forceActiveFocus(Qt::TabFocusReason);
        choose("reset");
        QVERIFY(editor()->isPlain() && editor()->canUndo());
        QTRY_VERIFY(part("more")->hasActiveFocus());
    }

    void asksBeforeChangesAreLost()
    {
        show(photo(3000, 2000));
        QSignalSpy closed(m_view, SIGNAL(closed()));
        editor()->mirror();
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QCOMPARE(closed.count(), 0);
        auto *dialog = m_view->findChild<QObject *>(u"discardDialog"_s);
        QVERIFY(dialog);
        QTRY_VERIFY(dialog->property("opened").toBool());
        QVERIFY(QMetaObject::invokeMethod(dialog, "reject"));
        QTRY_VERIFY(!dialog->property("visible").toBool());
        QCOMPARE(closed.count(), 0);
        QVERIFY(isMirrored(*editor()));

        editor()->undo();
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QCOMPARE(closed.count(), 1);
    }

    void staysOpenWhenAnEditCannotBeSaved()
    {
        show(photo(3000, 2000));
        QSignalSpy closed(m_view, SIGNAL(closed()));
        QSignalSpy saved(m_view, SIGNAL(saved(QString, QString)));
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        editor()->mirror();
        QTest::keyClick(m_window.get(), Qt::Key_S, Qt::ControlModifier);
        QCOMPARE(failed.count(), 1);
        QCOMPARE(closed.count(), 0);
        QVERIFY(isMirrored(*editor()) && editor()->canUndo());

        // Without a change there is nothing to save.
        editor()->undo();
        QTest::keyClick(m_window.get(), Qt::Key_S, Qt::ControlModifier);
        QCOMPARE(failed.count(), 1);
        QCOMPARE(closed.count(), 1);
        QCOMPARE(saved.count(), 0);
    }

    void nothingIsEditedBeforeThePhotoIsThere()
    {
        show(refusal(elea::bridge::ErrorKind::LaterEdit));
        QVERIFY(!m_view->property("ready").toBool());
        QVERIFY(!part("save")->isEnabled() && !part("compare")->isEnabled() && !part("mirror")->isEnabled());
        QTest::keyClick(m_window.get(), Qt::Key_R);
        QTest::keyClick(m_window.get(), Qt::Key_O);
        QVERIFY(editor()->isPlain());
        QVERIFY(!part("original")->isVisible());
        QSignalSpy closed(m_view, SIGNAL(closed()));
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QCOMPARE(closed.count(), 1);
    }

private:
    using CurveChannel = elea::bridge::CurveChannel;

    PhotoVersions *versions() const
    {
        return m_view->findChild<PhotoVersions *>(u"versions"_s);
    }

    static QByteArray editOf(const QByteArray &adjustments)
    {
        return R"({"mirrored":false,"quarterTurns":0,"straighten":0,"crop":{"left":0,"top":0,"width":1,"height":1},"adjustments":{)"
            + adjustments + "}}";
    }

    static rust::Box<elea::bridge::PhotoStates> statesOf(const QByteArray &shown, const QByteArray &versions)
    {
        const QByteArray state = shown.isEmpty() ? QByteArray() : R"({"edit":)" + shown + "}";
        return elea::bridge::photo_states_of({state.constData(), size_t(state.size())},
                                             {versions.constData(), size_t(versions.size())});
    }

    // What it says instead of asking for a name.
    QString saveAs()
    {
        choose("saveVersion");
        return m_view->property("told").toString();
    }

    void openRetouch()
    {
        QVERIFY(m_view->setProperty("detailed", true) && m_view->setProperty("masking", true));
        QVERIFY(m_view->setProperty("retouching", true));
        open(Part::Retouch);
    }

    void openEyes()
    {
        openRetouch();
        QVERIFY(m_view->setProperty("eyes", true));
        settleLayout();
        click("eyes");
    }

    EyeTool *eyes() const
    {
        return m_view->findChild<EyeTool *>(u"eyeTool"_s);
    }

    // Clicks on a pupil and waits until it is corrected.
    void setEye(qreal x, qreal y)
    {
        const qsizetype before = eyes()->marks().size();
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(x, y));
        QTRY_COMPARE(eyes()->marks().size(), before + 1);
        settleLayout();
    }

    // Whether the photo is developed with its spots; it is never both with and without them.
    bool hasSpotsInIt() const
    {
        return (*editor()->darkroom()->room())->has_retouching_of(*editor()->settings().light());
    }

    // Has a spot there and waits for what it shows.
    void setSpot(qreal x, qreal y)
    {
        const qsizetype before = spots()->marks().size();
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(x, y));
        QTRY_COMPARE(spots()->marks().size(), before + 1);
        settleLayout();
    }

    // Where in the photo what a spot shows is.
    QPointF source(int index) const
    {
        return spots()->marks().at(index).toMap().value(u"source"_s).toPointF() / spots()->scaling();
    }

    QList<QPointF> points(CurveChannel channel = CurveChannel::All) const
    {
        QList<QPointF> points;
        for (const elea::bridge::Spot &spot : editor()->settings().curve(channel))
            points.append({spot.x, spot.y});
        return points;
    }

    bool isInView(const QQuickItem *item) const
    {
        for (const QQuickItem *view = item->parentItem(); view; view = view->parentItem()) {
            if (view->inherits("QQuickFlickable"))
                return view->contains(item->mapToItem(view, QPointF()))
                    && view->contains(item->mapToItem(view, QPointF(item->width(), item->height())));
        }
        return false;
    }
};

QTEST_MAIN(TestPhotoEditor)
#include "tst_photoeditor.moc"
