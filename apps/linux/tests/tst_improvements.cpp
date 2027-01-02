#include "editorcase.h"
#include "heldworkers.h"
#include "improvements.h"

#include <QAbstractItemModelTester>
#include <QSemaphore>
#include <QSignalSpy>
#include <QThreadPool>

using elea::bridge::ErrorKind;
using elea::bridge::SubjectState;
using Kind = Improvements::Kind;
using State = Improvements::State;

// A green field under a sky of the one colour and, every other 20 pixels, the other.
static elea::bridge::OpenedEditor field(QColor one, QColor other)
{
    constexpr quint32 kWidth = 300;
    constexpr quint32 kHeight = 200;
    rust::Vec<std::uint8_t> pixels;
    pixels.reserve(size_t(kWidth) * kHeight * 4);
    for (quint32 y = 0; y < kHeight; ++y) {
        for (quint32 x = 0; x < kWidth; ++x) {
            const QColor colour = y > 130 ? QColor(60, 90, 40) : x / 20 % 2 == 0 ? one : other;
            for (const int channel : {colour.red(), colour.green(), colour.blue(), 255})
                pixels.push_back(std::uint8_t(channel));
        }
    }
    return {ErrorKind::None, {}, elea::bridge::new_editor(kWidth, kHeight),
            elea::bridge::new_darkroom(kWidth, kHeight, std::move(pixels), false)};
}

static elea::bridge::OpenedEditor cloudy()
{
    return field({70, 120, 200}, {225, 228, 235});
}

class TestImprovements : public EditorCase
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        qRegisterMetaType<Improvements::Kind>();
    }

    void nothingIsOfferedWhereNoSkyCanBeFound()
    {
        show(cloudy());
        QVERIFY(!part("improvementChips")->isVisible() && part("lookControls")->isVisible());
        QVERIFY(!part("improvementHint")->isVisible());
        QCOMPARE(all()->skyState(), State::Unasked);
        QVERIFY(m_view->setProperty("missesSky", true));
        QVERIFY(part("improvementHint")->property("text").toString().endsWith(u"says what is still missing for that under “Subject selection”."_s));
        QVERIFY(m_view->setProperty("missesSubjects", true));
        QVERIFY(part("improvementHint")->property("text").toString().contains(u"“Subject selection” has to be on"_s));
    }

    void theSkyIsImprovedAtATouch()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(cloudy());
        const QAbstractItemModelTester tester(all());
        QVERIFY(m_view->setProperty("sky", true));
        // By itself, and without a word of it.
        QCOMPARE(all()->skyState(), State::Searching);
        QVERIFY(part("improvementChips")->isVisible() && part("lookControls")->isVisible());
        QCOMPARE(tool()->search(), MaskTool::Search::None);
        all()->setAnswer(foundTheSky());
        QTRY_COMPARE(all()->skyState(), State::Found);
        QVERIFY(!editor()->isUnsaved() && !editor()->canUndo());
        QVERIFY(tool()->knowsSky());

        settleLayout();
        click("improveSky");
        QVERIFY(!part("lookControls")->isVisible() && part("improveSky")->property("chosen").toBool());
        QCOMPARE(names(), (QStringList{u"None"_s, u"Bluer"_s, u"Dramatic"_s, u"Evening light"_s}));
        QVERIFY(tile(0)->property("chosen").toBool() && !part("chosenImprovement")->isVisible());
        QTRY_VERIFY(std::ranges::all_of(QList{0, 1, 2, 3}, [this](int row) { return !picture(row).isNull(); }));
        QVERIFY(picture(1) != picture(0) && picture(2) != picture(1) && picture(3) != picture(2));

        settleLayout();
        click("improvement3");
        QCOMPARE(all()->kind(), Kind::Evening);
        QCOMPARE(tool()->names().size(), 2);
        QVERIFY(part("chosenImprovement")->isVisible() && tile(3)->property("chosen").toBool());
        QCOMPARE(all()->strength(), all()->start());
        choose("showHistory");
        settleLayout();
        QCOMPARE(titles().front(), u"Sky: Evening light, 60 %"_s);
        QVERIFY(QMetaObject::invokeMethod(m_view, "toggleHistory"));

        // One takes the place of the other.
        settleLayout();
        click("improvement1");
        QCOMPARE(all()->kind(), Kind::Bluer);
        QCOMPARE(tool()->names().size(), 1);
        editor()->undo();
        QCOMPARE(all()->kind(), Kind::Evening);
        editor()->undo();
        QCOMPARE(all()->kind(), Kind::Nothing);
        QVERIFY(!part("chosenImprovement")->isVisible());
    }

    void theSameTileOnceMoreTakesItAway_data()
    {
        QTest::addColumn<int>("row");
        QTest::addColumn<int>("told");
        QTest::newRow("the same") << 2 << 1;
        QTest::newRow("none") << 0 << 0;
    }

    void theSameTileOnceMoreTakesItAway()
    {
        QFETCH(const int, row);
        QFETCH(const int, told);
        showFound(cloudy());
        tool()->add(MaskTool::Kind::Sky);
        QSignalSpy spoken(part("improvementControls"), SIGNAL(told(QString)));
        click("improvement2");
        QCOMPARE(tool()->names().size(), 2);
        settleLayout();
        click(qPrintable(u"improvement%1"_s.arg(row)));
        QCOMPARE(all()->kind(), Kind::Nothing);
        QCOMPARE(tool()->names().size(), 1);
        // What shows that it is gone is only seen.
        QCOMPARE(spoken.size(), told);
        if (told > 0)
            QCOMPARE(spoken.front().front().toString(), u"“Dramatic” was taken away."_s);
    }

    void itsStrengthIsOneStep()
    {
        showFound(cloudy());
        click("improvement3");
        settleLayout();
        auto *slider = find(part("improvementStrength"), u"slider"_s);
        slider->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Left, Qt::ShiftModifier);
        QTest::keyClick(m_window.get(), Qt::Key_Left, Qt::ShiftModifier);
        QCOMPARE(all()->strength(), 40);
        for (int press = 0; press < 5; ++press)
            QTest::keyClick(m_window.get(), Qt::Key_Left, Qt::ShiftModifier);
        QCOMPARE(all()->strength(), 1);
        QCOMPARE(all()->kind(), Kind::Evening);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QCOMPARE(all()->strength(), 60);
        all()->setStrength(90);
        editor()->settle();
        QTest::qWait(0);
        while (all()->strength() != 60 || editor()->settings().step() > 1)
            editor()->undo();
        QCOMPARE(all()->kind(), Kind::Evening);
        editor()->undo();
        QCOMPARE(all()->kind(), Kind::Nothing);
    }

    void theKeysGoThroughTheTiles()
    {
        showFound(cloudy());
        tile(0)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QVERIFY(tile(2)->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(all()->kind(), Kind::Dramatic);
        QVERIFY(tile(2)->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(all()->kind(), Kind::Bluer);
    }

    void whatDoesNotSuitTheSkyIsLeftOutWithAReason()
    {
        showFound(field({70, 120, 200}, {70, 120, 200}));
        QCOMPARE(names(), (QStringList{u"None"_s, u"Bluer"_s}));
        QCOMPARE(text("unsuited"), u"“Dramatic” is missing because there are hardly any clouds. “Evening light” is missing because this sky is all blue."_s);

        // What the photo has is there though.
        editor()->change([](elea::bridge::Editor &editor) {
            editor.improve(*editor.improvable(elea::bridge::SubjectKind::Sky), elea::bridge::Improvement::Evening, 30, false);
        });
        QCOMPARE(names(), (QStringList{u"None"_s, u"Bluer"_s, u"Evening light"_s}));
        QCOMPARE(all()->start(), 60);
        settleLayout();
        tile(2)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(names(), (QStringList{u"None"_s, u"Bluer"_s}));
        QTRY_VERIFY(tile(0)->hasActiveFocus());
    }

    void aWhiteSkyHasNothingToBringOut()
    {
        showFound(field(Qt::white, Qt::white));
        QCOMPARE(names(), QStringList());
        QCOMPARE(text("unsuited"), u"This sky is almost only white. There is nothing in it to bring out."_s);
    }

    void aSearchThatFailedIsToldToThoseWhoAsk()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(cloudy());
        QVERIFY(m_view->setProperty("sky", true));
        QSignalSpy spoken(part("improvementControls"), SIGNAL(told(QString)));
        all()->setAnswer(answered(SubjectState::Failed, ErrorKind::Offline));
        QCOMPARE(all()->skyState(), State::Failed);
        QCOMPARE(spoken.size(), 0);

        settleLayout();
        click("improveSky");
        QCOMPARE(all()->state(), State::Searching);
        QCOMPARE(text("improvementProblem"), u"Looking for the sky … This may take some seconds."_s);
        QVERIFY(!tile(1)->isEnabled());
        QTRY_COMPARE(spoken.size(), 1);
        all()->setAnswer(answered(SubjectState::Failed, ErrorKind::ServerMemoryLow));
        settleLayout();
        QCOMPARE(names(), QStringList());
        QCOMPARE(text("improvementProblem"), u"The server has too little free memory to find the sky right now. Try again later."_s);
        click("retryImprovement");
        QCOMPARE(all()->state(), State::Searching);
        all()->setAnswer(answered(SubjectState::NothingClear, ErrorKind::None));
        QCOMPARE(all()->state(), State::None);
        QVERIFY(text("improvementProblem").startsWith(u"No sky was found in this photo."_s));
        QVERIFY(!part("retryImprovement")->isVisible());
        // That there is none stays so.
        settleLayout();
        click("improveSky");
        QCOMPARE(all()->state(), State::None);
    }

    void whatWasSavedCanBeChangedWithoutTheServer()
    {
        auto opened = cloudy();
        const auto sky = foundSky();
        opened.editor->use_subject(*sky);
        opened.room->learn_subject(*sky);
        opened.editor->improve(*opened.editor->improvable(elea::bridge::SubjectKind::Sky), elea::bridge::Improvement::Dramatic, 35, false);
        show(std::move(opened));
        QTRY_COMPARE(all()->skyState(), State::Found);
        settleLayout();
        click("improveSky");
        QCOMPARE(names().size(), 4);
        QCOMPARE(all()->kind(), Kind::Dramatic);
        QCOMPARE(all()->strength(), 35);
        all()->setStrength(50);
        QCOMPARE(all()->strength(), 50);
        settleLayout();
        click("improvement1");
        QCOMPARE(all()->kind(), Kind::Bluer);
    }

    void whyThereIsNoRoomForOneIsTold()
    {
        showFound(cloudy());
        for (int mask = 1; mask < tool()->most(); ++mask)
            tool()->add(MaskTool::Kind::Circle);
        // It takes two masks.
        QVERIFY(tile(1)->isEnabled() && tile(2)->isEnabled() && !tile(3)->isEnabled());
        QCOMPARE(text("improvementFull"), u"A photo has at most 8 masks."_s);
        tool()->remove();
        QVERIFY(tile(3)->isEnabled());
        QCOMPARE(text("improvementFull"), QString());
    }

    void oneGoesOnWithItAsMasks()
    {
        showFound(cloudy());
        QVERIFY(m_view->setProperty("detailed", true) && m_view->setProperty("masking", true));
        tool()->add(MaskTool::Kind::Circle);
        click("improvement3");
        settleLayout();
        click("adjustImprovement");
        QCOMPARE(m_view->property("part").toInt(), int(Part::Masks));
        QCOMPARE(chips(), (QStringList{u"Circle 1"_s, u"Sky 1"_s, u"Everything but the sky 1"_s}));
        QCOMPARE(tool()->chosen(), 1);

        // Then they are masks like all others.
        editor()->change([](elea::bridge::Editor &editor) { editor.set_mask_amount(1, LightSetting::Exposure, 1); });
        open(Part::Looks);
        QCOMPARE(all()->kind(), Kind::Nothing);
        QVERIFY(!part("chosenImprovement")->isVisible());
    }

    // A further shape would come to another mask.
    void aShapeIsNotLookedForAnyLongerOnceTheMasksHaveOtherPlaces()
    {
        showFound(cloudy());
        const HeldWorkers held(m_library->subjectWorker());
        click("improvement3");
        QVERIFY(m_view->setProperty("subjects", true));
        tool()->add(MaskTool::Kind::Circle);
        tool()->addShape(MaskTool::Kind::Subject, MaskTool::Joining::Add);
        QCOMPARE(tool()->search(), MaskTool::Search::Running);
        all()->setStrength(40);
        QCOMPARE(tool()->search(), MaskTool::Search::Running);
        all()->choose(0);
        QCOMPARE(tool()->search(), MaskTool::Search::None);
        tool()->add(MaskTool::Kind::Subject);
        all()->choose(1);
        QCOMPARE(tool()->search(), MaskTool::Search::Running);
    }

    void anotherPhotoBeginsAnew()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(cloudy());
        QVERIFY(m_view->setProperty("sky", true));
        const auto answer = foundTheSky();
        all()->setAnswer(answer);
        QTRY_COMPARE(all()->skyState(), State::Found);
        all()->choosePart(Improvements::Part::Sky);
        all()->choose(1);
        editor()->setKey(2);
        QCOMPARE(all()->skyState(), State::Unasked);
        QCOMPARE(all()->rowCount(), 0);
        editor()->setResult(cloudy());
        QCOMPARE(all()->part(), Improvements::Part::Photo);
        QCOMPARE(all()->skyState(), State::Searching);
    }

    // The one for the sky, which nobody waits for, leaves room for what the user asks for.
    void aMaskIsLookedForBesideTheSky()
    {
        QSemaphore answer;
        QSemaphore done;
        m_library->subjectWorker().start([&answer] { answer.acquire(); });
        m_library->subjectWorker().start([&done] { done.release(); });
        QVERIFY(done.tryAcquire(1, 10'000));
        answer.release();
        m_library->subjectWorker().waitForDone();
    }

private:
    Improvements *all() const
    {
        return m_view->findChild<Improvements *>(u"improvements"_s);
    }

    QQuickItem *tile(int row) const
    {
        return part(qPrintable(u"improvement%1"_s.arg(row)));
    }

    QImage picture(int row) const
    {
        return all()->data(all()->index(row), Improvements::PictureRole).value<QImage>();
    }

    QString text(const char *name) const
    {
        return part(name)->property("text").toString();
    }

    QStringList names() const
    {
        QStringList names;
        for (int row = 0; row < all()->rowCount(); ++row)
            names.append(tile(row)->property("name").toString());
        return names;
    }

    // The photo with its sky found and chosen.
    void showFound(elea::bridge::OpenedEditor opened)
    {
        const auto sky = foundSky();
        opened.editor->use_subject(*sky);
        opened.room->learn_subject(*sky);
        show(std::move(opened));
        QTRY_COMPARE(all()->skyState(), State::Found);
        settleLayout();
        click("improveSky");
        settleLayout();
    }
};

QTEST_MAIN(TestImprovements)
#include "tst_improvements.moc"
