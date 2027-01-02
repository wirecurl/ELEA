#include "editorcase.h"
#include "heldworkers.h"
#include "improvements.h"

#include <QAbstractItemModelTester>
#include <QSemaphore>
#include <QSignalSpy>
#include <QThreadPool>

#include <optional>

using elea::bridge::ErrorKind;
using elea::bridge::SubjectState;
using Kind = Improvements::Kind;
using State = Improvements::State;
using Of = Improvements::Part;

// A field under a sky of the one colour and, every other 20 pixels, the other.
static elea::bridge::OpenedEditor field(QColor one, QColor other, QColor ground = QColor(60, 90, 40))
{
    constexpr quint32 kWidth = 300;
    constexpr quint32 kHeight = 200;
    rust::Vec<std::uint8_t> pixels;
    pixels.reserve(size_t(kWidth) * kHeight * 4);
    for (quint32 y = 0; y < kHeight; ++y) {
        for (quint32 x = 0; x < kWidth; ++x) {
            const QColor colour = y > 130 ? ground : x / 20 % 2 == 0 ? one : other;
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
        all()->setAnswer(Of::Sky, foundTheSky());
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
        all()->setAnswer(Of::Sky, answered(SubjectState::Failed, ErrorKind::Offline));
        QCOMPARE(all()->skyState(), State::Failed);
        QCOMPARE(spoken.size(), 0);

        settleLayout();
        click("improveSky");
        QCOMPARE(all()->state(), State::Searching);
        QCOMPARE(text("improvementProblem"), u"Looking for the sky … This may take some seconds."_s);
        QVERIFY(!tile(1)->isEnabled());
        QTRY_COMPARE(spoken.size(), 1);
        all()->setAnswer(Of::Sky, answered(SubjectState::Failed, ErrorKind::ServerMemoryLow));
        settleLayout();
        QCOMPARE(names(), QStringList());
        QCOMPARE(text("improvementProblem"), u"The server has too little free memory to find the sky right now. Try again later."_s);
        click("retryImprovement");
        QCOMPARE(all()->state(), State::Searching);
        all()->setAnswer(Of::Sky, answered(SubjectState::NothingClear, ErrorKind::None));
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
        all()->setAnswer(Of::Sky, answer);
        QTRY_COMPARE(all()->skyState(), State::Found);
        all()->choosePart(Of::Sky);
        all()->choose(1);
        editor()->setKey(2);
        QCOMPARE(all()->skyState(), State::Unasked);
        QCOMPARE(all()->rowCount(), 0);
        editor()->setResult(cloudy());
        QCOMPARE(all()->part(), Of::Photo);
        QCOMPARE(all()->skyState(), State::Searching);
    }

    // Those for the sky and for persons, which nobody waits for, leave room for what the user asks for.
    void aMaskIsLookedForBesideTheSkyAndPersons()
    {
        QSemaphore answer;
        QSemaphore done;
        for (int search = 0; search < 2; ++search)
            m_library->subjectWorker().start([&answer] { answer.acquire(); });
        m_library->subjectWorker().start([&done] { done.release(); });
        QVERIFY(done.tryAcquire(1, 10'000));
        answer.release(2);
        m_library->subjectWorker().waitForDone();
    }

    void personsAreAskedForOnceTheSkyIsAnswered_data()
    {
        QTest::addColumn<PhotoLibrary::SubjectAnswer>("sky");
        QTest::addColumn<State>("state");
        QTest::newRow("found") << foundTheSky() << State::Found;
        QTest::newRow("none") << answered(SubjectState::NothingClear, ErrorKind::None) << State::None;
        QTest::newRow("failed") << answered(SubjectState::Failed, ErrorKind::Offline) << State::Failed;
    }

    void personsAreAskedForOnceTheSkyIsAnswered()
    {
        QFETCH(const PhotoLibrary::SubjectAnswer, sky);
        QFETCH(const State, state);
        std::optional<HeldWorkers> held(m_library->subjectWorker());
        searchForBoth();
        answerWhatWasAsked(held);
        all()->setAnswer(Of::Sky, sky);
        QCoreApplication::sendPostedEvents(m_library.get());
        QTRY_COMPARE(all()->skyState(), state);
        // Had they been asked for before, they had failed by now.
        QCOMPARE(all()->subjectState(), State::Searching);
        held.reset();
        QTRY_COMPARE(all()->subjectState(), State::Failed);
    }

    void personsDoNotWaitForTheSkyOnceSomeoneAsks()
    {
        std::optional<HeldWorkers> held(m_library->subjectWorker());
        searchForBoth();
        all()->choosePart(Of::Subject);
        QCOMPARE(all()->skyState(), State::Searching);
        answerWhatWasAsked(held);
        QCoreApplication::sendPostedEvents(m_library.get());
        QCOMPARE(all()->subjectState(), State::Failed);
    }

    void personsAreImprovedTogetherOrOneByOne()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(cloudy());
        QVERIFY(m_view->setProperty("persons", true));
        QCOMPARE(all()->subjectState(), State::Searching);
        QCOMPARE(readOut("improveSubject"), u"People, is being looked for"_s);
        QVERIFY(part("lookControls")->isVisible());
        all()->setAnswer(everyone());
        QTRY_COMPARE(all()->subjectState(), State::Found);
        QVERIFY(!editor()->isUnsaved() && !editor()->canUndo() && all()->people().isEmpty());

        settleLayout();
        click("improveSubject");
        QCOMPARE(names(), (QStringList{u"None"_s, u"Brighter"_s, u"Stand out"_s, u"Rest in grey"_s}));
        QCOMPARE(text("unsuited"), QString());
        QCOMPARE(people(), (QStringList{u"All"_s, u"Person A, left"_s, u"Person B, middle"_s, u"Person C, right"_s}));
        QCOMPARE(chosenPerson(), 0);
        QTRY_VERIFY(!picture(0).isNull() && !picture(3).isNull() && picture(3) != picture(0));

        settleLayout();
        click("improvement2");
        QCOMPARE(all()->kind(), Kind::StandOut);
        all()->setStrength(70);
        editor()->settle();
        // What they all had goes over to one.
        settleLayout();
        click("improvePerson2");
        QCOMPARE(chosenPerson(), 2);
        QCOMPARE(all()->kind(), Kind::StandOut);
        QCOMPARE(all()->strength(), 70);
        QCOMPARE(tool()->names().size(), 2);
        QCOMPARE(tool()->names().constFirst().toMap().value(u"kind"_s).value<MaskTool::Kind>(), MaskTool::Kind::Person);
        editor()->undo();
        QCOMPARE(chosenPerson(), 0);
        QCOMPARE(all()->strength(), 70);
        editor()->redo();

        // The next one is for the same.
        all()->choose(2);
        QCOMPARE(all()->kind(), Kind::Nothing);
        QCOMPARE(chosenPerson(), 2);
        QTRY_COMPARE(all()->state(), State::Found);
        all()->choose(1);
        QCOMPARE(all()->kind(), Kind::Brighter);
        QCOMPARE(chosenPerson(), 2);
    }

    void thatOfTheSkyStaysBesideThatOfPersons()
    {
        const HeldWorkers held(m_library->subjectWorker());
        showFound(cloudy());
        click("improvement3");
        QVERIFY(m_view->setProperty("persons", true));
        all()->setAnswer(everyone());
        QTRY_COMPARE(all()->subjectState(), State::Found);
        settleLayout();
        click("improveSubject");
        QCOMPARE(all()->kind(), Kind::Nothing);
        settleLayout();
        click("improvement1");
        QCOMPARE(all()->kind(), Kind::Brighter);
        QCOMPARE(tool()->names().size(), 3);
        settleLayout();
        click("improvePerson1");
        QCOMPARE(chosenPerson(), 1);
        all()->choosePart(Of::Sky);
        QCOMPARE(all()->kind(), Kind::Evening);
        QVERIFY(all()->people().isEmpty());
    }

    void theKeysGoThroughThePersons()
    {
        showPersons(cloudy());
        part("improvePerson0")->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QVERIFY(part("improvePerson2")->hasActiveFocus());
        QCOMPARE(chosenPerson(), 0);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(chosenPerson(), 2);
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(chosenPerson(), 1);
        QVERIFY(part("improvePerson1")->hasActiveFocus());
    }

    void howStrongItIsComesIntoViewInASmallWindow()
    {
        showPersons(cloudy());
        QQuickItem *page = part("improvementControls");
        while (!page->inherits("QQuickFlickable"))
            page = page->parentItem();
        m_view->setHeight(460);
        settleLayout();
        QVERIFY(page->property("contentHeight").toReal() > 0);
        click("improvement3");
        const QQuickItem *laid = part("chosenImprovement");
        QTRY_VERIFY(page->property("contentY").toReal() > 0);
        // The name of the chosen tile may take a line more in its weight, which moves that down with the next frame.
        QTRY_VERIFY(laid->mapToItem(page, QPointF(0, laid->height())).y() <= page->height());
        // And stays there once the view is let go of.
        const qreal end = laid->mapToItem(page, QPointF(0, laid->height())).y() + page->property("contentY").toReal();
        QVERIFY(end < page->property("contentHeight").toReal());
    }

    void onePersonIsNotAskedFor()
    {
        showPersons(cloudy(), personsFound({{'a', 0.1, 0.3, 0.1, 1}}));
        QVERIFY(!part("improvementPeople")->isVisible());
        QCOMPARE(names().size(), 4);
        click("improvement1");
        QCOMPARE(all()->kind(), Kind::Brighter);
    }

    void whatSuitsNobodyIsLeftOutWithAReason()
    {
        const QColor grey(128, 128, 128);
        showPersons(field(grey, grey, grey));
        QCOMPARE(names(), (QStringList{u"None"_s, u"Brighter"_s, u"Stand out"_s}));
        QCOMPARE(text("unsuited"), u"“Rest in grey” is missing because the rest has hardly any colour already."_s);
        showPersons(cloudy(), personsFound({{'a', 0, 1, 0, 1}}));
        QCOMPARE(names(), (QStringList{u"None"_s, u"Brighter"_s}));
        QCOMPARE(text("unsuited"), u"“Stand out” and “Rest in grey” are missing because there is hardly anything of the photo around."_s);
    }

    void whatElseThePhotoIsOfIsLookedForOnlyOnceSomeoneAsks()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(cloudy());
        QVERIFY(m_view->setProperty("persons", true));
        all()->setAnswer(personsFound({}));
        QCOMPARE(all()->subjectState(), State::Unasked);
        QCOMPARE(part("improveSubject")->property("text").toString(), u"Subject"_s);
        settleLayout();
        click("improveSubject");
        QCOMPARE(all()->state(), State::Searching);
        QCOMPARE(text("improvementProblem"), u"Looking for the subject … This may take some seconds."_s);
        all()->setAnswer(Of::Subject, answered(SubjectState::Failed, ErrorKind::Offline));
        QCOMPARE(text("improvementProblem"), PhotoLibrary::describeLive(PhotoLibrary::Problem::Offline));
        settleLayout();
        click("retryImprovement");
        QCOMPARE(all()->state(), State::Searching);
        all()->setAnswer(Of::Subject, found());
        QTRY_COMPARE(all()->state(), State::Found);
        QCOMPARE(names().size(), 4);
        QVERIFY(tool()->knowsSubject() && !part("improvementPeople")->isVisible());
        settleLayout();
        click("improvement3");
        QCOMPARE(all()->kind(), Kind::GreyAround);
        editor()->undo();

        editor()->setKey(2);
        editor()->setResult(cloudy());
        all()->choosePart(Of::Subject);
        all()->setAnswer(personsFound({}));
        QCOMPARE(all()->state(), State::Searching);
        all()->setAnswer(Of::Subject, answered(SubjectState::NothingClear, ErrorKind::None));
        QCOMPARE(text("improvementProblem"),
                 u"No clear subject was found in this photo. You can paint over it with the brush instead."_s);
    }

    void aSearchForPersonsThatFailedIsBegunAgain()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(cloudy());
        QVERIFY(m_view->setProperty("persons", true));
        const auto fail = [this](ErrorKind error) {
            all()->setAnswer(std::make_shared<const elea::bridge::PersonsAnswer>(
                elea::bridge::PersonsAnswer{SubjectState::Failed, error, elea::bridge::new_found_persons()}));
        };
        fail(ErrorKind::TooManySubjects);
        QCOMPARE(all()->subjectState(), State::Failed);
        settleLayout();
        click("improveSubject");
        QCOMPARE(text("improvementProblem"), u"Looking for persons … This may take some seconds."_s);
        fail(ErrorKind::SubjectsDisabled);
        QCOMPARE(text("improvementProblem"), u"Telling persons apart is turned off on this server."_s);
        settleLayout();
        click("retryImprovement");
        QCOMPARE(all()->state(), State::Searching);
    }

    void besideMasksOfTwoSelectionsOnlyWhoHasOneCanBeImproved()
    {
        showPersons(cloudy());
        const auto give = [this](const elea::bridge::FoundSubject &found, elea::bridge::MaskKind kind) {
            editor()->darkroom()->learnSubject(found);
            editor()->change([&found, kind](elea::bridge::Editor &editor) {
                editor.use_subject(found);
                editor.add_mask(kind);
            });
        };
        give(*foundSky(), elea::bridge::MaskKind::Sky);
        give(*everyone()->persons->subject_of(1), elea::bridge::MaskKind::Person);
        QCOMPARE(chosenPerson(), 2);
        QVERIFY(!part("improvePerson0")->isEnabled() && !part("improvePerson1")->isEnabled() && part("improvePerson2")->isEnabled());
        QCOMPARE(text("peopleLimit"),
                 u"The masks of this photo are of two selections already. Only a person who has a mask can be chosen."_s);
        QTRY_COMPARE(all()->state(), State::Found);
        QVERIFY(tile(1)->isEnabled());

        // And nobody beside others.
        tool()->choose(1);
        tool()->remove();
        give(*foundSubject(), elea::bridge::MaskKind::Subject);
        QCOMPARE(all()->state(), State::Full);
        QCOMPARE(names(), QStringList());
        QCOMPARE(text("improvementFull"),
                 u"The masks of a photo can be of two selections of subject, sky and persons at most. Delete one of these masks first."_s);
        QVERIFY(!part("improvePerson1")->isEnabled());
        editor()->undo();
        QVERIFY(part("improvePerson1")->isEnabled());
    }

    void anotherPhotoHasOtherPersons()
    {
        showPersons(cloudy());
        all()->choosePerson(1);
        editor()->setKey(2);
        QVERIFY(all()->people().isEmpty());
        editor()->setResult(cloudy());
        QCOMPARE(all()->subjectState(), State::Searching);
        all()->choosePart(Of::Subject);
        all()->setAnswer(everyone());
        QCOMPARE(chosenPerson(), 0);
    }

    void whatPersonsHaveCanBeChangedWithoutTheServer()
    {
        auto opened = cloudy();
        const auto persons = everyone();
        opened.room->learn_persons(*persons->persons);
        opened.editor->improve(*persons->persons->improvable(0), elea::bridge::Improvement::GreyAround, 80, false);
        show(std::move(opened));
        QTRY_COMPARE(all()->subjectState(), State::Found);
        settleLayout();
        click("improveSubject");
        QCOMPARE(part("improveSubject")->property("text").toString(), u"People"_s);
        QCOMPARE(all()->kind(), Kind::GreyAround);
        QCOMPARE(all()->strength(), 80);
        QVERIFY(all()->people().isEmpty());
        settleLayout();
        click("improvement2");
        QCOMPARE(all()->kind(), Kind::StandOut);
    }

private:
    static PhotoLibrary::PersonsAnswer everyone()
    {
        return std::make_shared<const elea::bridge::PersonsAnswer>(elea::bridge::PersonsAnswer{
            SubjectState::Found, ErrorKind::None,
            foundEveryone({{'a', 0.1, 0.3, 0.1, 1}, {'b', 0.45, 0.6, 0.2, 0.9}, {'c', 0.7, 0.95, 0.6, 0.8}})});
    }

    QStringList people() const
    {
        QStringList names;
        for (int index = 0; index < all()->people().size(); ++index)
            names.append(readOut(qPrintable(u"improvePerson%1"_s.arg(index))));
        return names;
    }

    // -1 for nobody.
    int chosenPerson() const
    {
        const QVariantList people = all()->people();
        const auto chosen = std::ranges::find_if(people, [](const QVariant &person) { return person.toMap().value(u"chosen"_s).toBool(); });
        return chosen == people.end() ? -1 : int(chosen - people.begin());
    }

    // The photo with the searches for its sky and for persons on, and the first of them running.
    void searchForBoth()
    {
        show(cloudy());
        QVERIFY(m_view->setProperty("sky", true) && m_view->setProperty("persons", true));
        QCOMPARE(all()->skyState(), State::Searching);
        QCOMPARE(all()->subjectState(), State::Searching);
    }

    // Has the library, which is signed in nowhere, fail at all it was asked until now. Nobody hears of that before the next
    // events, and what is asked from now on waits again.
    void answerWhatWasAsked(std::optional<HeldWorkers> &held)
    {
        held.reset();
        m_library->subjectWorker().waitForDone();
        held.emplace(m_library->subjectWorker());
    }

    // The photo with these persons found, and their improvements chosen.
    void showPersons(elea::bridge::OpenedEditor opened, const PhotoLibrary::PersonsAnswer &persons = everyone())
    {
        show(std::move(opened));
        const HeldWorkers held(m_library->subjectWorker());
        QVERIFY(m_view->setProperty("persons", true));
        all()->setAnswer(persons);
        QTRY_COMPARE(all()->subjectState(), State::Found);
        settleLayout();
        click("improveSubject");
        settleLayout();
    }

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
