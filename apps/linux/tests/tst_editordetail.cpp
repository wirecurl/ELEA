#include "closeup.h"
#include "editorcase.h"
#include "heldworkers.h"
#include "sensorlight.h"

#include <QSignalSpy>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <array>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

namespace {

elea::bridge::LightBehind behind()
{
    return {elea::bridge::LightState::Ready, sensorLight(300, 200)};
}

} // namespace

class TestEditorDetail : public EditorCase
{
    Q_OBJECT

private slots:
    void detailIsThereForAServerThatDrawsIt()
    {
        show(photo(3000, 2000));
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Clarity, 0, 30); });
        QCOMPARE(part("parts")->property("count").toInt(), 4);
        QCOMPARE(value(LightSetting::Clarity), 30.0);

        QVERIFY(m_view->setProperty("detailed", true));
        QCOMPARE(part("parts")->property("count").toInt(), 5);
        open(Part::Detail);
        QVERIFY(part("detailControls")->isVisible() && part("histogram")->isVisible());
        QCOMPARE(find(amount(Setting::Clarity), u"slider"_s)->property("value").toReal(), 30.0);
        const std::array settings{std::pair{Setting::Texture, LightSetting::Texture},
                                  std::pair{Setting::Clarity, LightSetting::Clarity},
                                  std::pair{Setting::Dehaze, LightSetting::Dehaze},
                                  std::pair{Setting::Vignette, LightSetting::Vignette}};
        for (const auto &[shown, setting] : settings) {
            const double before = value(setting);
            find(amount(shown), u"slider"_s)->forceActiveFocus();
            QTest::keyClick(m_window.get(), Qt::Key_Left);
            QCOMPARE(value(setting), before - 1);
        }

        // Another server while it is open.
        QVERIFY(m_view->setProperty("detailed", false));
        settleLayout();
        QVERIFY(!part("detailControls")->isVisible() && part("colourControls")->isVisible());
        QCOMPARE(value(LightSetting::Clarity), 29.0);
    }

    void theShapeOfAVignetteIsBehindItsIcon()
    {
        show(photo(3000, 2000));
        QVERIFY(m_view->setProperty("detailed", true));
        open(Part::Detail);
        QVERIFY(!amount(Setting::VignetteMidpoint)->isVisible());
        click("vignetteShape");
        settleLayout();
        QVERIFY(amount(Setting::VignetteMidpoint)->isVisible());
        QVERIFY(!amount(Setting::VignetteMidpoint)->isEnabled());

        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Vignette, 0, -40); });
        for (const auto &[shown, setting] : {std::pair{Setting::VignetteMidpoint, LightSetting::VignetteMidpoint},
                                             std::pair{Setting::VignetteFeather, LightSetting::VignetteFeather},
                                             std::pair{Setting::VignetteRoundness, LightSetting::VignetteRoundness}}) {
            QVERIFY(amount(shown)->isEnabled());
            const double before = value(setting);
            find(amount(shown), u"slider"_s)->forceActiveFocus();
            QTest::keyClick(m_window.get(), Qt::Key_Left);
            QCOMPARE(value(setting), before - 1);
            QTest::keyClick(m_window.get(), Qt::Key_Delete);
            QCOMPARE(value(setting), before);
        }
        click("vignetteShape");
        QVERIFY(!amount(Setting::VignetteMidpoint)->isVisible());
    }

    void sharpnessAndNoiseAreThereForAServerThatDrawsThem()
    {
        show(photo(3000, 2000));
        QVERIFY(m_view->setProperty("detailed", true));
        QVERIFY(m_view->setProperty("refining", false));
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Noise, 0, 30); });
        open(Part::Detail);
        for (const Setting hidden : {Setting::Sharpness, Setting::SharpnessRadius, Setting::Noise, Setting::ColorNoise})
            QVERIFY(!amount(hidden)->isVisible());
        QCOMPARE(value(LightSetting::Noise), 30.0);

        QVERIFY(m_view->setProperty("refining", true));
        settleLayout();
        QVERIFY(amount(Setting::Sharpness)->isVisible() && !amount(Setting::SharpnessRadius)->isVisible());
        click("sharpnessShape");
        settleLayout();
        QVERIFY(amount(Setting::SharpnessRadius)->isVisible() && !amount(Setting::SharpnessRadius)->isEnabled());
        for (const auto &[shown, setting, step] :
             {std::tuple{Setting::Sharpness, LightSetting::Sharpness, 1.0},
              std::tuple{Setting::SharpnessRadius, LightSetting::SharpnessRadius, 0.1},
              std::tuple{Setting::SharpnessProtection, LightSetting::SharpnessProtection, 1.0},
              std::tuple{Setting::Noise, LightSetting::Noise, 1.0},
              std::tuple{Setting::ColorNoise, LightSetting::ColorNoise, 1.0}}) {
            const double before = value(setting);
            QVERIFY(amount(shown)->isEnabled());
            find(amount(shown), u"slider"_s)->forceActiveFocus();
            QTest::keyClick(m_window.get(), Qt::Key_Right);
            QVERIFY2(qAbs(value(setting) - before - step) < 1e-9, qPrintable(QString::number(value(setting))));
        }
        const auto written = [this] {
            return find(amount(Setting::SharpnessRadius), u"field"_s)->property("displayText").toString();
        };
        QCOMPARE(written(), u"1.1"_s);
        find(amount(Setting::SharpnessRadius), u"slider"_s)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(written(), u"1"_s);
        QCOMPARE(value(LightSetting::SharpnessRadius), 1.0);
    }

    void theMagnifierIsThereWhileNoiseIsSet()
    {
        showRefining(photo(3000, 2000));
        const QQuickItem *magnifier = part("magnifierLayer");
        QTest::qWait(50);
        QVERIFY(!magnifier->isVisible());
        QCOMPARE(picture()->status(), FullPicture::Status::Failed);

        // Nobody is signed in, which is said.
        slide(Setting::Noise);
        QTRY_VERIFY(magnifier->isVisible());
        QCOMPARE(part("magnifierStatus")->property("text").toString(), u"Actual pixels couldn’t be loaded"_s);
        picture()->setImage(grey(3000, 2000));
        QTRY_VERIFY(closeUp()->isReady());
        QCOMPARE(part("magnifierStatus")->property("text").toString(), QString());
        // Beside what it enlarges, which is around the middle of an even photo.
        QCOMPARE(closeUp()->shown().center(), QPointF(1500, 1000));
        const auto area = [this](const char *name) {
            const QQuickItem *item = part(name);
            return QRectF(item->mapToScene({0, 0}), item->size());
        };
        QVERIFY(!area("magnifier").intersects(area("magnified")));
        QVERIFY(area("canvas").contains(area("magnifier")));

        // It goes by itself, and other settings do not bring it.
        QTRY_VERIFY_WITH_TIMEOUT(!magnifier->isVisible(), 6000);
        slide(Setting::Clarity);
        QTest::qWait(50);
        QVERIFY(!magnifier->isVisible());

        // It stays for as long as a slider is held.
        QQuickItem *slider = find(amount(Setting::Sharpness), u"slider"_s);
        bringIntoView(slider);
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, middleOf(slider));
        QTRY_VERIFY(magnifier->isVisible());
        QTest::qWait(3400);
        QVERIFY(magnifier->isVisible());
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, middleOf(slider));
        QVERIFY(magnifier->isVisible());

        open(Part::Light);
        QTRY_VERIFY(!magnifier->isVisible());
        QCOMPARE(picture()->status(), FullPicture::Status::None);
    }

    void theMagnifierIsPutElsewhere()
    {
        showRefining(photo(3000, 2000));
        picture()->setImage(grey(3000, 2000));
        const auto middle = [this] { return closeUp()->shown().center(); };
        const auto at = [this](qreal x, qreal y) {
            const QQuickItem *shown = part("picture");
            return shown->mapToScene(QPointF(x * shown->width(), y * shown->height())).toPoint();
        };
        // The keys bring it along.
        part("canvas")->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTRY_VERIFY(part("magnifierLayer")->isVisible() && closeUp()->isReady());
        slide(Setting::Noise);
        const QPointF start = middle();
        part("canvas")->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QCOMPARE(middle(), start - QPointF(60, 0));
        QTest::keyClick(m_window.get(), Qt::Key_Down, Qt::ShiftModifier);
        QCOMPARE(middle(), start + QPointF(-60, 240));

        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, at(0.2, 0.2));
        QVERIFY((middle() - QPointF(600, 400)).manhattanLength() < 20);
        QTest::mouseMove(m_window.get(), at(0.25, 0.3));
        QVERIFY((middle() - QPointF(750, 600)).manhattanLength() < 20);
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, at(0.25, 0.3));
        // Up to the edge of the photo.
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at(0.001, 0.001));
        QCOMPARE(closeUp()->shown().topLeft(), QPointF(0, 0));
        // What the crop leaves is what there is to see.
        editor()->change([](elea::bridge::Editor &settings) {
            settings.grab();
            settings.drag(-1, 0, 1500, 0);
        });
        QVERIFY(closeUp()->shown().left() >= 1500);
        // A worker looks for the busiest place of that, which moves it once more.
        QTRY_COMPARE(middle(), QPointF(2250, 1000));

        // One on the magnifier shows the photo as before, which is said below it: nothing lies over its picture.
        const QQuickItem *note = part("originalNote");
        const QPoint glass = middleOf(part("magnifier"));
        const QPointF shown = middle();
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, glass);
        QVERIFY(closeUp()->isPlain() && note->isVisible());
        QCOMPARE(note->property("text").toString(), u"Before"_s);
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, glass);
        QVERIFY(!closeUp()->isPlain() && !note->isVisible());
        QCOMPARE(middle(), shown);
        compare();
        QVERIFY(closeUp()->isPlain());
    }

    void aPhotoInItsOwnPixelsNeedsNoMagnifier()
    {
        showRefining(photo(300, 200));
        slide(Setting::Sharpness);
        part("canvas")->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTest::qWait(50);
        QVERIFY(!part("magnifierLayer")->isVisible());
        QCOMPARE(picture()->status(), FullPicture::Status::None);
    }

    void grainIsThereForAServerThatDrawsIt()
    {
        show(photo(3000, 2000));
        QVERIFY(m_view->setProperty("detailed", true));
        QVERIFY(m_view->setProperty("grained", false));
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Grain, 0, 30); });
        open(Part::Detail);
        QVERIFY(amount(Setting::Vignette)->isVisible() && !amount(Setting::Grain)->isVisible());
        QCOMPARE(value(LightSetting::Grain), 30.0);

        QVERIFY(m_view->setProperty("grained", true));
        settleLayout();
        QVERIFY(amount(Setting::Grain)->isVisible() && !amount(Setting::GrainSize)->isVisible());
        click("grainShape");
        settleLayout();
        QVERIFY(!amount(Setting::VignetteMidpoint)->isVisible());
        for (const auto &[shown, setting] : {std::pair{Setting::Grain, LightSetting::Grain},
                                             std::pair{Setting::GrainSize, LightSetting::GrainSize},
                                             std::pair{Setting::GrainRoughness, LightSetting::GrainRoughness}}) {
            const double before = value(setting);
            find(amount(shown), u"slider"_s)->forceActiveFocus();
            QTest::keyClick(m_window.get(), Qt::Key_Left);
            QCOMPARE(value(setting), before - 1);
        }
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Grain, 0, 0); });
        QVERIFY(!amount(Setting::GrainSize)->isEnabled() && !amount(Setting::GrainRoughness)->isEnabled());
    }

    void grainLiesOverThePhotoButNotWhileItIsCropped()
    {
        show(photo(300, 200));
        open(Part::Light);
        // The brightest less the darkest of a square in the middle.
        const auto spread = [this] {
            const QImage image = m_window->grabWindow();
            const QPoint middle = middleOf(part("picture"));
            int least = 255;
            int most = 0;
            for (int y = -20; y < 20; ++y) {
                for (int x = -20; x < 20; ++x) {
                    const int grey = qGray(image.pixel(middle + QPoint(x, y)));
                    least = std::min(least, grey);
                    most = std::max(most, grey);
                }
            }
            return most - least;
        };
        QTRY_VERIFY(qAbs(qGray(m_window->grabWindow().pixel(middleOf(part("picture")))) - 128) <= 1);
        // The sign that it loads fades out over it.
        QTRY_COMPARE(spread(), 0);
        const auto set = [this](double grain) {
            editor()->change([grain](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Grain, 0, grain); });
        };
        set(100);
        QTRY_VERIFY(spread() > 40);
        const int strong = spread();
        set(30);
        QTRY_VERIFY(spread() < strong / 2);
        QVERIFY(spread() > 5);

        open(Part::Crop);
        QCOMPARE(spread(), 0);
        open(Part::Light);
        QTRY_VERIFY(spread() > 5);
        compare();
        QTRY_COMPARE(spread(), 0);
        compare();
        QTRY_VERIFY(spread() > 5);
        set(0);
        QTRY_COMPARE(spread(), 0);
    }

    void theVignetteLiesOverTheCrop()
    {
        show(photo(300, 200));
        editor()->setRatio(PhotoEditor::Ratio::Square);
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Vignette, 0, -100); });
        open(Part::Light);
        const auto *veil = part("vignette");
        const QRectF shown = veil->mapRectToScene(veil->boundingRect());
        const auto grey = [this, &shown](qreal x, qreal y) {
            const QPointF at = shown.topLeft() + QPointF(x * shown.width(), y * shown.height());
            return qGray(m_window->grabWindow().pixel(at.toPoint()));
        };
        QTRY_VERIFY(qAbs(grey(0.5, 0.5) - 128) <= 1);
        QTRY_VERIFY(grey(0.02, 0.02) < 40);
        QVERIFY(qAbs(grey(0.02, 0.02) - grey(0.98, 0.98)) <= 4);

        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Vignette, 0, 100); });
        QTRY_VERIFY(grey(0.02, 0.02) > 200);
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Vignette, 0, 0); });
        QTRY_VERIFY(qAbs(grey(0.02, 0.02) - 128) <= 1);
    }

    void moreColoursComeWhileNothingIsHeld_data()
    {
        QTest::addColumn<bool>("isKey");
        QTest::addColumn<bool>("isBefore");
        QTest::newRow("a slider that is held when they come") << false << false;
        QTest::newRow("a key that is held when they come") << true << false;
        QTest::newRow("a slider that is taken while they are developed") << false << true;
    }

    void moreColoursComeWhileNothingIsHeld()
    {
        QFETCH(const bool, isKey);
        QFETCH(const bool, isBefore);
        show(photo(600, 400));
        open(Part::Light);
        editor()->change([](elea::bridge::Editor &settings) {
            QVERIFY(settings.add_mask(elea::bridge::MaskKind::Circle) >= 0);
        });
        QTRY_VERIFY(editor()->darkroom()->photo());
        const QPoint start = middleOf(find(amount(Setting::Exposure), u"slider"_s));
        const auto hold = [&] {
            if (isKey)
                QTest::keyPress(m_window.get(), Qt::Key_Shift);
            else
                QTest::mousePress(m_window.get(), Qt::LeftButton, {}, start);
        };
        const auto letGo = [&] {
            if (isKey)
                QTest::keyRelease(m_window.get(), Qt::Key_Shift);
            else
                QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, start + QPoint(20, 0));
        };
        auto workers = isBefore ? std::make_unique<HeldWorkers>(*m_library) : nullptr;
        if (!isBefore)
            hold();
        editor()->setWide(wide(600, 400));
        if (isBefore)
            hold();
        workers.reset();
        if (!isKey)
            QTest::mouseMove(m_window.get(), start + QPoint(20, 0));
        // What is held goes on with the colours it began with, also when it rests.
        QTest::qWait(500);
        QVERIFY(!editor()->isWide());
        const qreal exposure = value(LightSetting::Exposure);
        QVERIFY(isKey || exposure > 0);
        letGo();
        QTRY_VERIFY(editor()->isWide());
        const auto shown = editor()->darkroom()->photo();
        QCOMPARE(shown->photo.pixelColor(10, 10), QColor(250, 90, 20));
        QCOMPARE(shown->healed.pixelColor(10, 10).red(), 255);
        QCOMPARE(value(LightSetting::Exposure), exposure);
        QCOMPARE(editor()->settings().masks().size(), size_t(1));
    }

    void aPhotoStaysAsItIsWithoutMoreColours()
    {
        show(photo(600, 400));
        QTRY_VERIFY(editor()->darkroom()->photo());
        const auto before = editor()->darkroom()->photo();
        for (const auto state : {elea::bridge::WideState::None, elea::bridge::WideState::Making})
            editor()->setWide({state, elea::bridge::new_darkroom(1, 1, {}, false)});
        QTest::qWait(300);
        QCOMPARE(editor()->darkroom()->photo(), before);
        QVERIFY(!editor()->isWide());

        // Those of a photo that was left belong to nothing.
        editor()->setKey(-1);
        editor()->setWide(wide(600, 400));
        QTest::qWait(100);
        QVERIFY(!editor()->darkroom()->photo() && !editor()->darkroom()->room());
    }

    void whatAsksForNothingStartsFromTheLightAtOnce()
    {
        show(photo(600, 400));
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Contrast, 0, 20); });
        editor()->settle();
        QVERIFY(!isLit());
        editor()->setLight(behind());
        QTRY_VERIFY(isLit());
        editor()->undo();
        QVERIFY(!editor()->canUndo());

        // From now on what asks for other light gets it from there.
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Exposure, 0, -1); });
        QTRY_VERIFY(isRelit());
        QCOMPARE(value(LightSetting::Exposure), -1.0);
    }

    void whatWasDoneGoesOverToTheLightInOneStep()
    {
        show(photo(600, 400));
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Temperature, 0, 60); });
        editor()->settle();
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Contrast, 0, 20); });
        editor()->settle();
        // One right after the other, as after a photo was opened.
        editor()->setWide(wide(600, 400));
        editor()->setLight(behind());
        QTRY_VERIFY(isLit());
        QVERIFY(editor()->isWide());
        // The slider reaches further there.
        const qreal carried = value(LightSetting::Temperature);
        QVERIFY(carried > 0 && carried < 60);
        QTRY_VERIFY(isRelit());

        editor()->undo();
        QCOMPARE(value(LightSetting::Temperature), 60.0);
        QCOMPARE(value(LightSetting::Contrast), 20.0);
        QTRY_VERIFY(!isLit());
        editor()->redo();
        QCOMPARE(value(LightSetting::Temperature), carried);
        QTRY_VERIFY(isLit());

        // The server has it anew, which is no step.
        editor()->setLight(behind());
        QSignalSpy relit(editor()->darkroom(), &Darkroom::relit);
        QTRY_COMPARE(relit.count(), 1);
        QVERIFY(isLit() && !editor()->canRedo());
        editor()->undo();
        QCOMPARE(value(LightSetting::Temperature), 60.0);
    }

    void theLightWaitsForWhatIsHeld()
    {
        show(photo(600, 400));
        open(Part::Colour);
        QTRY_VERIFY(editor()->darkroom()->photo());
        const QPoint start = middleOf(find(amount(Setting::Temperature), u"slider"_s));
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, start);
        editor()->setLight(behind());
        QTest::mouseMove(m_window.get(), start + QPoint(20, 0));
        QTest::qWait(500);
        QVERIFY(!isLit());
        const qreal temperature = value(LightSetting::Temperature);
        QVERIFY(temperature > 0);
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, start + QPoint(20, 0));
        QTRY_VERIFY(isLit());
        QVERIFY(value(LightSetting::Temperature) < temperature);
        editor()->undo();
        QCOMPARE(value(LightSetting::Temperature), temperature);
    }

    void theLightWaitsForANumberThatIsTyped()
    {
        show(photo(600, 400));
        open(Part::Colour);
        QTRY_VERIFY(editor()->darkroom()->photo());
        auto *field = find(amount(Setting::Temperature), u"field"_s);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(field));
        QTest::keyClick(m_window.get(), Qt::Key_A, Qt::ControlModifier);
        QTest::keyClick(m_window.get(), Qt::Key_6);
        editor()->setLight(behind());
        QTest::qWait(500);
        QVERIFY(!isLit());
        QTest::keyClick(m_window.get(), Qt::Key_0);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(value(LightSetting::Temperature), 60.0);
        QTRY_VERIFY(isLit());
        QVERIFY(value(LightSetting::Temperature) < 60.0);
    }

    void withoutTheLightWhatStartedFromItGoesOnFromThePicture()
    {
        show(photo(600, 400));
        editor()->setLight(behind());
        QTRY_VERIFY(isLit());
        editor()->change([](elea::bridge::Editor &settings) { settings.set_amount(LightSetting::Temperature, 0, 40); });
        QTRY_VERIFY(isRelit());
        // What the server cannot tell, or has not made yet, changes nothing.
        for (const auto state : {elea::bridge::LightState::Unknown, elea::bridge::LightState::Making,
                                 elea::bridge::LightState::Same})
            editor()->setLight({state, noLight()});
        QTest::qWait(300);
        QVERIFY(isLit());
        QCOMPARE(value(LightSetting::Temperature), 40.0);

        editor()->setLight({elea::bridge::LightState::Refused, noLight()});
        QTRY_VERIFY(!isLit());
        QVERIFY(!(*editor()->darkroom()->room())->has_light());
        QVERIFY(value(LightSetting::Temperature) > 40);
        editor()->undo();
        QVERIFY(!editor()->canUndo() && !isLit());

        // That of a photo that was left belongs to nothing.
        editor()->setKey(-1);
        editor()->setLight(behind());
        QTest::qWait(100);
        QVERIFY(!editor()->darkroom()->photo() && !editor()->darkroom()->room());
    }

private:
    void showRefining(elea::bridge::OpenedEditor opened)
    {
        show(std::move(opened));
        QVERIFY(m_view->setProperty("detailed", true) && m_view->setProperty("refining", true));
        open(Part::Detail);
        QTRY_VERIFY(picture()->status() != FullPicture::Status::Loading);
    }

    CloseUp *closeUp() const
    {
        return m_view->findChild<CloseUp *>();
    }

    // By a key.
    void slide(Setting setting)
    {
        find(amount(setting), u"slider"_s)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right);
    }

    // Whether the photo is drawn from the light behind it.
    bool isLit()
    {
        const auto photo = editor()->darkroom()->photo();
        return photo && (*photo->development)->is_lit();
    }

    // Whether that is changed as well.
    bool isRelit()
    {
        const auto photo = editor()->darkroom()->photo();
        return isLit() && (*photo->development)->relight_size() > 0;
    }
};

QTEST_MAIN(TestEditorDetail)
#include "tst_editordetail.moc"
