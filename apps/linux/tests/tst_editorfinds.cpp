#include "editorcase.h"
#include "heldworkers.h"

#include <QAccessible>
#include <QSignalSpy>
#include <QtQml/QQmlExtensionPlugin>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

class TestEditorFinds : public EditorCase
{
    Q_OBJECT

private slots:
    void aMaskIsOfTheSubjectOnceThatIsFound()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("maskShapes", true));
        QVERIFY2(!item("addSubject")->property("visible").toBool(), "nobody would find it");
        QVERIFY(m_view->setProperty("subjects", true));
        pick("addMask", "addMaskMenu", "addSubject");
        QCOMPARE(tool()->search(), MaskTool::Search::Running);
        QCOMPARE(part("searchText")->property("text").toString(), u"Looking for the subject …"_s);
        QVERIFY(part("search")->isVisible() && !part("noMasks")->isVisible() && chips().isEmpty());
        // Something else may be done meanwhile.
        tool()->add(MaskTool::Kind::Circle);

        // Another mask must not come under what is held.
        const QPoint middle = middleOf(part("maskHandle0"));
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, middle);
        tool()->setAnswer(found());
        QCOMPARE(tool()->search(), MaskTool::Search::Running);
        QCOMPARE(chips(), QStringList{u"Circle 1"_s});
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, middle);
        QTRY_COMPARE(chips(), (QStringList{u"Circle 1"_s, u"Subject 1"_s}));
        QCOMPARE(tool()->chosen(), 1);
        QCOMPARE(tool()->kind(), MaskTool::Kind::Subject);
        settleLayout();
        QVERIFY(!part("search")->isVisible() && !part("maskFrame")->isVisible() && !part("feather")->isVisible());
        const auto covered = [&](qreal x) {
            const QImage picture = qobject_cast<MaskAreaLayer *>(part("maskArea"))->picture();
            return picture.isNull() ? -1 : qAlpha(picture.pixel(int(x * picture.width()), picture.height() / 2));
        };
        QTRY_VERIFY(covered(0.35) > 100 && covered(0.9) == 0);
        QTest::keyClick(m_window.get(), Qt::Key_B);
        QVERIFY(tool()->isPainting() && part("brushLayer")->isVisible());
        const QPoint right = middleOf(part("brushLayer")) + QPoint(part("brushLayer")->width() * 0.35, 0);
        drag(right - QPoint(20, 0), right + QPoint(20, 0));
        QTRY_VERIFY2(covered(0.35) > 100 && covered(0.85) > 100, "a brush adds to it");

        // From now on it is known, and nobody is needed to find it.
        QVERIFY(m_view->setProperty("subjects", false));
        pick("addMask", "addMaskMenu", "addBackground");
        QCOMPARE(chips(), (QStringList{u"Circle 1"_s, u"Subject 1"_s, u"Background 1"_s}));
        QCOMPARE(tool()->search(), MaskTool::Search::None);
        QTRY_VERIFY(covered(0.35) == 0 && covered(0.9) > 100);
        QVERIFY(tool()->isInverted() && !part("invert")->property("on").toBool());
        tool()->invert();
        QCOMPARE(chips(), (QStringList{u"Circle 1"_s, u"Subject 1"_s, u"Subject 2"_s}));

        tool()->choose(0);
        pickShape("subtractMenu", "subtractSubject");
        pickShape("uniteMenu", "uniteBackground");
        pickShape("withinMenu", "withinSubject");
        QCOMPARE(shapes(), (QStringList{u"Circle"_s, u"Subtract: Subject"_s, u"Add: Background"_s, u"Only within: Subject"_s}));
        settleLayout();
        for (const char *shape : {"shape1", "shape2", "shape3"})
            QCOMPARE(part(shape)->property("note").toString(), QString());
        QVERIFY(!item("subtractBackground")->property("visible").toBool()
                && !item("withinBackground")->property("visible").toBool());
        choose("showHistory");
        QCOMPARE(titles().mid(0, 3), (QStringList{u"Circle 1: only within (Subject)"_s, u"Circle 1: Background added"_s,
                                                  u"Circle 1: Subject subtracted"_s}));
    }

    void theSearchForTheSubjectEnds_data()
    {
        QTest::addColumn<QString>("by");
        for (const char *by : {"button", "escape", "undo", "history", "photo", "save", "mask", "another"})
            QTest::newRow(by) << QString::fromLatin1(by);
    }

    void theSearchForTheSubjectEnds()
    {
        QFETCH(const QString, by);
        const HeldWorkers held(m_library->subjectWorker());
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("maskShapes", true) && m_view->setProperty("subjects", true));
        QSignalSpy closed(m_view, SIGNAL(closed()));
        tool()->add(MaskTool::Kind::Gradient);
        tool()->add(MaskTool::Kind::Circle);
        tool()->addShape(MaskTool::Kind::Subject, MaskTool::Joining::Subtract);
        QCOMPARE(tool()->search(), MaskTool::Search::Running);
        settleLayout();
        if (by == u"button"_s) {
            click("stopSearch");
        } else if (by == u"escape"_s) {
            QTest::keyClick(m_window.get(), Qt::Key_Escape);
        } else if (by == u"undo"_s) {
            editor()->undo();
        } else if (by == u"history"_s) {
            choose("showHistory");
            settleLayout();
            click("state1");
        } else if (by == u"photo"_s) {
            editor()->setKey(2);
        } else if (by == u"save"_s) {
            editor()->save();
        } else if (by == u"mask"_s) {
            tool()->remove();
        } else {
            tool()->add(MaskTool::Kind::Background);
            QCOMPARE(tool()->search(), MaskTool::Search::Running);
            tool()->stopSearch();
        }
        QCOMPARE(tool()->search(), MaskTool::Search::None);
        QCOMPARE(closed.size(), 0);
        const QVariantList before = tool()->names();
        tool()->setAnswer(found());
        QCoreApplication::processEvents();
        QCOMPARE(tool()->names(), before);
        QVERIFY(!tool()->knowsSubject());
    }

    void theSubjectJoinsTheMaskItWasLookedForWhereverThatIs()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("maskShapes", true) && m_view->setProperty("subjects", true));
        tool()->add(MaskTool::Kind::Gradient);
        tool()->add(MaskTool::Kind::Circle);
        tool()->addShape(MaskTool::Kind::Subject, MaskTool::Joining::Within);
        tool()->choose(0);
        tool()->remove();
        QCOMPARE(tool()->search(), MaskTool::Search::Running);
        tool()->setAnswer(found());
        QTRY_COMPARE(tool()->search(), MaskTool::Search::None);
        QCOMPARE(chips(), QStringList{u"Circle 1"_s});
        QCOMPARE(shapes(), (QStringList{u"Circle"_s, u"Only within: Subject"_s}));
        QCOMPARE(tool()->shape(), 1);
    }

    void whyThereIsNoSubjectIsTold()
    {
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("subjects", true));
        const auto answer = [&](elea::bridge::SubjectState state, elea::bridge::ErrorKind error) {
            const HeldWorkers held(m_library->subjectWorker());
            tool()->add(MaskTool::Kind::Subject);
            tool()->setAnswer(answered(state, error));
            QTRY_VERIFY(tool()->search() != MaskTool::Search::Running);
            settleLayout();
        };
        answer(elea::bridge::SubjectState::NothingClear, elea::bridge::ErrorKind::None);
        QCOMPARE(part("searchText")->property("text").toString(),
                 u"No clear subject was found in this photo. You can paint over it with the brush instead."_s);
        answer(elea::bridge::SubjectState::Failed, elea::bridge::ErrorKind::ServerMemoryLow);
        QCOMPARE(part("searchText")->property("text").toString(), PhotoLibrary::describe(PhotoLibrary::Problem::ServerMemoryLow));
        QVERIFY(part("search")->isVisible() && chips().isEmpty());
        click("stopSearch");
        QVERIFY(!part("search")->isVisible() && part("noMasks")->isVisible());
        // Here no server knows the photo.
        tool()->add(MaskTool::Kind::Subject);
        QTRY_COMPARE(tool()->search(), MaskTool::Search::Failed);
    }

    void aMaskIsOfTheSkyOnceThatIsFound()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("maskShapes", true) && m_view->setProperty("sky", true));
        QSignalSpy told(part("maskControls"), SIGNAL(told(QString)));
        pick("addMask", "addMaskMenu", "addSky");
        QCOMPARE(part("searchText")->property("text").toString(), u"Looking for the sky …"_s);
        tool()->setAnswer(foundTheSky());
        QTRY_COMPARE(chips(), QStringList{u"Sky 1"_s});
        QCOMPARE(tool()->kind(), MaskTool::Kind::Sky);
        QCOMPARE(told.takeLast().front().toString(), u"The sky was found."_s);
        const auto covered = [&](qreal y) {
            const QImage picture = qobject_cast<MaskAreaLayer *>(part("maskArea"))->picture();
            return picture.isNull() ? -1 : qAlpha(picture.pixel(picture.width() / 2, int(y * picture.height())));
        };
        QTRY_VERIFY(covered(0.1) > 100 && covered(0.9) == 0);

        // From now on it is known, and the subject is not.
        QVERIFY(m_view->setProperty("sky", false));
        QVERIFY(tool()->knowsSky() && !tool()->knowsSubject());
        pick("addMask", "addMaskMenu", "addAroundSky");
        QCOMPARE(chips(), (QStringList{u"Sky 1"_s, u"Everything but the sky 1"_s}));
        QTRY_VERIFY(covered(0.1) == 0 && covered(0.9) > 100);
        QVERIFY(tool()->isInverted() && !part("invert")->property("on").toBool());
        pick("addMask", "addMaskMenu", "addCircle");
        pickShape("uniteMenu", "uniteAroundSky");
        pickShape("withinMenu", "withinSky");
        QCOMPARE(shapes(), (QStringList{u"Circle"_s, u"Add: Everything but the sky"_s, u"Only within: Sky"_s}));
        settleLayout();
        QCOMPARE(part("shape1")->property("note").toString(), QString());
        choose("showHistory");
        QCOMPARE(titles().mid(0, 2), (QStringList{u"Circle 1: only within (Sky)"_s, u"Circle 1: Everything but the sky added"_s}));
    }

    void aMaskIsOfTheSubjectOrOfTheSky()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("maskShapes", true) && m_view->setProperty("subjects", true)
                && m_view->setProperty("sky", true));
        tool()->add(MaskTool::Kind::Subject);
        tool()->setAnswer(found());
        QTRY_COMPARE(chips(), QStringList{u"Subject 1"_s});
        const QString other = u"A mask is of only one of these: the subject, the sky or one person. Add a mask of its own for this."_s;
        QCOMPARE(rows("uniteMenu", {"uniteSubject", "uniteBackground", "uniteSubjectProblem", "uniteSky", "uniteAroundSky",
                                    "uniteSkyProblem"}),
                 (QStringList{u"Subject"_s, u"Background"_s, u"(Sky)"_s, u"(Everything but the sky)"_s, other}));
        QCOMPARE(rows("subtractMenu", {"subtractSubject", "subtractBackground", "subtractSky", "subtractAroundSky"}),
                 (QStringList{u"Subject"_s, u"(Sky)"_s}));
        // Nobody is asked for what cannot be.
        tool()->addShape(MaskTool::Kind::Sky, MaskTool::Joining::Add);
        QCOMPARE(tool()->search(), MaskTool::Search::None);

        // For a mask of its own it is looked for.
        tool()->add(MaskTool::Kind::Sky);
        QCOMPARE(tool()->search(), MaskTool::Search::Running);
        tool()->setAnswer(foundTheSky());
        QTRY_COMPARE(chips(), (QStringList{u"Subject 1"_s, u"Sky 1"_s}));
        QCOMPARE(rows("uniteMenu", {"uniteSubject", "uniteSubjectProblem", "uniteSky", "uniteSkyProblem"}),
                 (QStringList{u"(Subject)"_s, other, u"Sky"_s}));
        QCOMPARE(rows("addMaskMenu", {"addSubject", "addSky", "addAroundSky", "subjectProblem", "skyProblem"}),
                 (QStringList{u"Subject"_s, u"Sky"_s, u"Everything but the sky"_s}));
    }

    // Meanwhile the mask it was looked for became one of the subject.
    void whatIsFoundTooLateIsTold()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("maskShapes", true));
        editor()->change([](elea::bridge::Editor &editor) { editor.use_subject(*foundSubject()); });
        tool()->add(MaskTool::Kind::Circle);
        tool()->addShape(MaskTool::Kind::Sky, MaskTool::Joining::Add);
        QCOMPARE(tool()->search(), MaskTool::Search::Running);
        tool()->addShape(MaskTool::Kind::Subject, MaskTool::Joining::Add);
        QCOMPARE(tool()->search(), MaskTool::Search::Running);
        tool()->setAnswer(foundTheSky());
        QTRY_COMPARE(tool()->search(), MaskTool::Search::NoRoom);
        QCOMPARE(part("searchText")->property("text").toString(),
                 u"A mask is of only one of these: the subject, the sky or one person. Add a mask of its own for this."_s);
        QCOMPARE(shapes(), (QStringList{u"Circle"_s, u"Add: Subject"_s}));
        tool()->stopSearch();
        QCOMPARE(tool()->searchFull(), MaskTool::Full::Nothing);
        // For a mask of its own it is there at once.
        tool()->add(MaskTool::Kind::Sky);
        QCOMPARE(chips(), (QStringList{u"Circle 1"_s, u"Sky 1"_s}));
    }

    // From another device, say.
    void masksOfPersonsAreNamedByWhomTheyLeaveOut()
    {
        show(photo(300, 200));
        openStates(R"([{"subject":{"map":"A","kind":"person"},"adjustments":{"exposure":1}},)"
                   R"({"subject":{"map":"C","kind":"person"},"inverted":true,"adjustments":{"exposure":1}},)"
                   R"({"circle":{"centre":[0.5,0.3],"radii":[0.2,0.2],"feather":50},"adjustments":{"exposure":1},)"
                   R"("parts":[{"subject":{"map":"A","kind":"person"},"inverted":true}]}])",
                   {u"Person 1 added, Everything but person 2 added and 1 more"_s});
        editor()->darkroom()->learnSubject(*foundSubject('a'));
        editor()->darkroom()->learnSubject(*foundSubject('c'));
        settleLayout();
        click("state1");
        QTRY_COMPARE(tool()->names().size(), 3);
        choose("showHistory");
        openMasks();
        QVERIFY(m_view->setProperty("maskShapes", true));
        QCOMPARE(chips(), (QStringList{u"Person 1"_s, u"Everything but person 2"_s, u"Circle 1"_s}));
        tool()->choose(1);
        QVERIFY2(tool()->isInverted() && !part("invert")->property("on").toBool(), "its name says so");
        tool()->choose(2);
        QCOMPARE(shapes(), (QStringList{u"Circle"_s, u"Add: Everything but one person"_s}));
        settleLayout();
        QCOMPARE(part("shape1")->property("note").toString(), QString());
        tool()->choose(1);
        tool()->remove();
        tool()->choose(0);
        tool()->invert();
        QCOMPARE(chips(), (QStringList{u"Everything but person 1"_s, u"Circle 1"_s}));
        choose("showHistory");
        QCOMPARE(titles().mid(0, 2), (QStringList{u"Everything but person 1 changed"_s, u"Everything but person 2 removed"_s}));
    }

    // Only other apps make them.
    void masksOfEveryoneAreNamedApartFromThoseOfOnePerson()
    {
        show(photo(300, 200));
        openStates(R"([{"subject":{"map":"A","kind":"everyone"},"adjustments":{"exposure":1}},)"
                   R"({"subject":{"map":"A","kind":"everyone"},"inverted":true,"adjustments":{"exposure":-1}},)"
                   R"({"subject":{"map":"C","kind":"person"},"adjustments":{"exposure":1}}])",
                   {u"All people 1 added, Everything but the people 1 added and 1 more"_s});
        editor()->darkroom()->learnSubject(*foundSubject('a'));
        editor()->darkroom()->learnSubject(*foundSubject('c'));
        settleLayout();
        click("state1");
        QTRY_COMPARE(tool()->names().size(), 3);
        choose("showHistory");
        openMasks();
        QCOMPARE(chips(), (QStringList{u"All people 1"_s, u"Everything but the people 1"_s, u"Person 1"_s}));
        tool()->choose(1);
        QVERIFY2(tool()->isInverted() && !part("invert")->property("on").toBool(), "its name says so");
        tool()->remove();
        tool()->choose(0);
        tool()->invert();
        QCOMPARE(chips(), (QStringList{u"Everything but the people 1"_s, u"Person 1"_s}));
        choose("showHistory");
        QCOMPARE(titles().mid(0, 2),
                 (QStringList{u"Everything but the people 1 changed"_s, u"Everything but the people 1 removed"_s}));
    }

    void improvementsAreToldByTheirNamesInsteadOfTheirMasks_data()
    {
        QTest::addColumn<QByteArray>("masks");
        QTest::addColumn<QString>("title");
        const QByteArray everyone = R"("subject":{"map":"A","kind":"everyone"})";
        const QByteArray sky = R"("subject":{"map":"C","kind":"sky"})";
        QTest::newRow("brighter") << QByteArray("[{" + everyone + R"(,"adjustments":{"exposure":0.45,"shadows":9,"saturation":3.6}}])")
                                  << u"All people: Brighter, 45 %"_s;
        QTest::newRow("stand out") << QByteArray("[{" + everyone + R"(,"adjustments":{"exposure":0.6,"shadows":12,"saturation":6}},{)"
                                                 + everyone + R"(,"inverted":true,"brightness":{"low":0,"high":80},)"
                                                 + R"("adjustments":{"exposure":-1.25,"saturation":-33}}])")
                                   << u"All people: Stand out, 100 %"_s;
        QTest::newRow("rest in grey")
            << QByteArray(R"([{"subject":{"map":"A"},"inverted":true,"adjustments":{"saturation":-100}}])")
            << u"Subject: Rest in grey, 100 %"_s;
        QTest::newRow("bluer") << QByteArray("[{" + sky + R"(,"color":{"red":-5,"yellow":-20,"tolerance":55},"adjustments":)"
                                             + R"({"exposure":-0.5,"temperature":-14,"tint":-3,"saturation":30,"dehaze":15}}])")
                               << u"Sky: Bluer, 50 %"_s;
        QTest::newRow("dramatic") << QByteArray("[{" + sky + R"(,"brightness":{"low":0,"high":80},"adjustments":)"
                                                + R"({"exposure":-1.5,"contrast":80,"saturation":5,"clarity":100,"dehaze":75}}])")
                                  << u"Sky: Dramatic, 100 %"_s;
        QTest::newRow("evening light")
            << QByteArray("[{" + sky + R"(,"color":{"red":-5,"yellow":-20,"tolerance":35,"inverted":true},"adjustments":)"
                          + R"({"exposure":-0.4,"temperature":95,"tint":34,"saturation":40}},{)" + sky
                          + R"(,"inverted":true,"adjustments":{"exposure":-0.25,"temperature":36,"tint":8}}])")
            << u"Sky: Evening light, 100 %"_s;
    }

    void improvementsAreToldByTheirNamesInsteadOfTheirMasks()
    {
        QFETCH(QByteArray, masks);
        QFETCH(QString, title);
        show(photo(300, 200));
        openStates(masks.constData(), title);
    }

    void anImprovementIsToldToBeGone()
    {
        show(photo(300, 200));
        openStates(R"([{"subject":{"map":"A","kind":"person"},"adjustments":{"exposure":1,"shadows":20,"saturation":8}},)"
                   R"({"gradient":{"from":[0.5,0.1],"to":[0.5,0.4]},"adjustments":{"contrast":5}}])",
                   {u"Person 1 added, Gradient 1 added"_s});
        editor()->darkroom()->learnSubject(*foundSubject('a'));
        settleLayout();
        click("state1");
        QTRY_COMPARE(tool()->names().size(), 2);
        choose("showHistory");
        openMasks();
        tool()->choose(0);
        tool()->remove();
        choose("showHistory");
        QCOMPARE(titles().constFirst(), u"Person: Brighter removed"_s);
    }

    void masksAreOfTwoMapsAtMost()
    {
        show(photo(300, 200));
        openStates(R"([{"subject":{"map":"A"},"adjustments":{"exposure":1}},{"subject":{"map":"C"},"adjustments":{"exposure":1}}])",
                   {u"Subject 1 added, Subject 2 added"_s});
        // With one of them alone it is not gone back to.
        editor()->darkroom()->learnSubject(*foundSubject('a'));
        settleLayout();
        click("state1");
        QTRY_VERIFY(!m_view->property("told").toString().isEmpty());
        QVERIFY(tool()->names().isEmpty());
        editor()->darkroom()->learnSubject(*foundSubject('c'));
        click("state1");
        QTRY_COMPARE(tool()->names().size(), 2);
        choose("showHistory");
        openMasks();
        QVERIFY(m_view->setProperty("maskShapes", true) && m_view->setProperty("sky", true));
        QCOMPARE(rows("addMaskMenu", {"addSubject", "subjectProblem", "addSky", "addAroundSky", "skyProblem"}),
                 (QStringList{u"Subject"_s, u"(Sky)"_s, u"(Everything but the sky)"_s,
                              u"The masks of a photo can be of two selections of subject, sky and persons at most. Delete one of these masks first."_s}));
        tool()->add(MaskTool::Kind::Sky);
        QCOMPARE(tool()->search(), MaskTool::Search::None);
    }

    void whatTheServerFindsIsOffered_data()
    {
        QTest::addColumn<QStringList>("is");
        QTest::addColumn<QStringList>("rows");
        const QString missing = u"Not set up yet. In the browser, the administration says what is missing under “Subject selection”."_s;
        QTest::newRow("nothing") << QStringList{} << QStringList{};
        QTest::newRow("an older server") << QStringList{u"subjects"_s} << QStringList{u"Subject"_s, u"Background"_s};
        QTest::newRow("both") << QStringList{u"subjects"_s, u"sky"_s}
                              << QStringList{u"Subject"_s, u"Background"_s, u"Sky"_s, u"Everything but the sky"_s};
        QTest::newRow("nothing, for admins") << QStringList{u"missesSubjects"_s} << QStringList{u"(Subject)"_s, missing};
        QTest::newRow("persons") << QStringList{u"persons"_s} << QStringList{u"Person"_s, u"Everything but one person"_s};
        QTest::newRow("no persons, for admins") << QStringList{u"subjects"_s, u"missesPersons"_s}
                                                << QStringList{u"Subject"_s, u"Background"_s, u"(Person)"_s, missing};
        QTest::newRow("no sky, for admins") << QStringList{u"subjects"_s, u"missesSky"_s}
                                            << QStringList{u"Subject"_s, u"Background"_s, u"(Sky)"_s, missing};
    }

    void whatTheServerFindsIsOffered()
    {
        QFETCH(const QStringList, is);
        QFETCH(const QStringList, rows);
        show(photo(300, 200));
        openMasks();
        for (const QString &name : is)
            QVERIFY(m_view->setProperty(name.toLatin1().constData(), true));
        QCOMPARE(this->rows("addMaskMenu", {"addSubject", "addBackground", "subjectProblem", "addSky", "addAroundSky", "skyProblem",
                                             "addPerson", "addAroundPerson", "personProblem"}),
                 rows);
    }

    void whyThereIsNoSkyIsTold_data()
    {
        using elea::bridge::ErrorKind;
        QTest::addColumn<ErrorKind>("error");
        QTest::addColumn<QString>("told");
        QTest::newRow("none") << ErrorKind::None << u"No sky was found in this photo. If that is wrong, you can paint over it with the brush instead."_s;
        QTest::newRow("disabled") << ErrorKind::SubjectsDisabled << u"Finding the sky is turned off on this server."_s;
        QTest::newRow("no model") << ErrorKind::SubjectsNotReady << u"The models that find the sky are not on the server yet. Try again later."_s;
        QTest::newRow("busy") << ErrorKind::TooManySubjects << u"Too many photos are waiting to have their sky found. Try again in a moment."_s;
        QTest::newRow("memory") << ErrorKind::ServerMemoryLow << u"The server has too little free memory to find the sky right now. Try again later."_s;
        QTest::newRow("failed") << ErrorKind::SubjectFailed << u"The sky of the photo could not be looked for. Try again."_s;
        QTest::newRow("offline") << ErrorKind::Offline << PhotoLibrary::describeLive(PhotoLibrary::Problem::Offline);
    }

    void whyThereIsNoSkyIsTold()
    {
        QFETCH(const elea::bridge::ErrorKind, error);
        QFETCH(const QString, told);
        const HeldWorkers held(m_library->subjectWorker());
        show(photo(300, 200));
        openMasks();
        tool()->add(MaskTool::Kind::Sky);
        const bool isFailure = error != elea::bridge::ErrorKind::None;
        tool()->setAnswer(answered(isFailure ? elea::bridge::SubjectState::Failed : elea::bridge::SubjectState::NothingClear, error));
        QTRY_VERIFY(tool()->search() != MaskTool::Search::Running);
        QCOMPARE(part("searchText")->property("text").toString(), told);
        QVERIFY(chips().isEmpty());
    }

    void aMaskIsOfThePersonWhoIsChosen()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("maskShapes", true) && m_view->setProperty("persons", true));
        QSignalSpy told(part("maskControls"), SIGNAL(told(QString)));
        pick("addMask", "addMaskMenu", "addPerson");
        QCOMPARE(part("searchText")->property("text").toString(), u"Looking for persons …"_s);
        QVERIFY(!part("personChoice")->isVisible());
        // Nobody is to be chosen under what is held.
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, middleOf(part("canvas")));
        tool()->setAnswer(foundThree());
        QCOMPARE(tool()->search(), MaskTool::Search::Running);
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, middleOf(part("canvas")));
        // Left where it is, it would point at who is found there as soon as the next frame is drawn.
        QTest::mouseMove(m_window.get(), QPoint(1, 1));
        QTRY_COMPARE(tool()->search(), MaskTool::Search::Choosing);
        QCOMPARE(told.takeLast().front().toString(), u"3 person(s) in the photo"_s);
        settleLayout();
        QVERIFY(part("personChoice")->isVisible() && part("personStage")->isVisible() && !part("maskControls")->isVisible());
        QCOMPARE(part("personsHeading")->property("text").toString(), u"Choose a person, here or on the photo."_s);
        QCOMPARE(part("personsLimit")->property("text").toString(),
                 u"All masks of a photo together can be of two selections at most: subject, sky or persons."_s);
        QCOMPARE(personNames(), (QStringList{u"Person A, left"_s, u"Person B, middle"_s, u"Person C, right"_s}));
        QCOMPARE(readOut("persons"), u"3 person(s) in the photo"_s);
        // The keys go on from there, though nothing shows it before one is pressed.
        QVERIFY(part("person0")->hasActiveFocus());
        QCOMPARE(m_view->property("pointedPerson").toInt(), -1);

        // A picture of somebody tall is of their upper part, and one of somebody wide of all of them.
        const auto cut = [&](int index) { return tool()->persons().at(index).toMap().value(u"cut"_s).toRectF(); };
        QCOMPARE(cut(0), QRectF(30, 13.6, 60, 80));
        QCOMPARE(cut(2), QRectF(210, 120, 75, 40));
        const auto tint = [&](int index) { return find(m_view, u"personArea%1"_s.arg(index)); };
        QTRY_VERIFY(!qobject_cast<PersonLayer *>(tint(1))->picture().isNull());
        const QImage picture = qobject_cast<PersonLayer *>(tint(1))->picture();
        QVERIFY(qAlpha(picture.pixel(picture.width() / 2, picture.height() / 2)) > 100 && qAlpha(picture.pixel(2, 2)) == 0);

        QTest::mouseMove(m_window.get(), onPhoto(0.2, 0.5));
        QTRY_COMPARE(m_view->property("pointedPerson").toInt(), 0);
        QCOMPARE(tint(0)->opacity(), 1);
        QCOMPARE(tint(1)->opacity(), 0.15);
        QCOMPARE(part("personStage")->cursor().shape(), Qt::PointingHandCursor);
        QTest::mouseMove(m_window.get(), onPhoto(0.4, 0.5));
        QTRY_COMPARE(m_view->property("pointedPerson").toInt(), -1);
        QCOMPARE(tint(1)->opacity(), 0.5);
        QTest::mouseMove(m_window.get(), middleOf(part("person1")));
        QTRY_COMPARE(m_view->property("pointedPerson").toInt(), 1);
        QTest::mouseMove(m_window.get(), middleOf(part("person2")));
        QTRY_COMPARE(m_view->property("pointedPerson").toInt(), 2);

        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, onPhoto(0.4, 0.5));
        QCOMPARE(tool()->search(), MaskTool::Search::Choosing);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, onPhoto(0.5, 0.5));
        QCOMPARE(tool()->search(), MaskTool::Search::None);
        QCOMPARE(chips(), QStringList{u"Person 1"_s});
        QCOMPARE(told.takeLast().front().toString(), u"Person 1"_s);
        settleLayout();
        QVERIFY(part("maskControls")->isVisible() && !part("personChoice")->isVisible() && !part("personStage")->isVisible());
        QVERIFY(part("canvas")->hasActiveFocus());
        const auto covered = [&](qreal x) {
            const QImage area = qobject_cast<MaskAreaLayer *>(part("maskArea"))->picture();
            return area.isNull() ? -1 : qAlpha(area.pixel(int(x * area.width()), area.height() / 2));
        };
        QTRY_VERIFY(covered(0.52) > 100 && covered(0.2) == 0);

        // Who the next one is of is asked again.
        pick("addMask", "addMaskMenu", "addAroundPerson");
        QCOMPARE(tool()->search(), MaskTool::Search::Running);
        tool()->setAnswer(foundThree());
        QTRY_COMPARE(tool()->search(), MaskTool::Search::Choosing);
        settleLayout();
        QCOMPARE(part("personsHeading")->property("text").toString(), u"Choose the person to leave out, here or on the photo."_s);
        click("person0");
        QCOMPARE(chips(), (QStringList{u"Person 1"_s, u"Everything but person 2"_s}));
        QTRY_VERIFY(covered(0.2) == 0 && covered(0.52) > 100 && covered(0.9) > 100);
        tool()->choose(0);
        QTRY_VERIFY(covered(0.52) > 100 && covered(0.9) == 0);

        // A mask is of one of them only, so there is nobody to ask for. Nobody has to be found for it either.
        QVERIFY(m_view->setProperty("persons", false));
        QCOMPARE(rows("subtractMenu", {"subtractPerson", "subtractAroundPerson", "subtractPersonProblem"}), QStringList{u"Person"_s});
        pickShape("uniteMenu", "uniteAroundPerson");
        QCOMPARE(shapes(), (QStringList{u"Person"_s, u"Add: Everything but one person"_s}));
        QCOMPARE(tool()->search(), MaskTool::Search::None);
        QTRY_VERIFY(covered(0.52) > 100 && covered(0.2) > 100);
    }

    void aPersonIsChosenByKeys()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("persons", true));
        tool()->add(MaskTool::Kind::Person);
        QTest::keyClick(m_window.get(), Qt::Key_Shift);
        tool()->setAnswer(personsFound({{'a', 0.05, 0.15, 0.2, 0.9}, {'b', 0.25, 0.35, 0.2, 0.9}, {'c', 0.45, 0.55, 0.2, 0.9},
                                        {'d', 0.65, 0.75, 0.2, 0.9}, {'e', 0.85, 0.95, 0.2, 0.9}}));
        QTRY_VERIFY(part("person0")->hasActiveFocus());
        const auto at = [&](const char *name) { return part(name)->hasActiveFocus(); };
        const auto press = [&](Qt::Key key) { QTest::keyClick(m_window.get(), key); };
        QCOMPARE(m_view->property("pointedPerson").toInt(), 0);
        press(Qt::Key_Left);
        QVERIFY(at("person0"));
        press(Qt::Key_Down);
        QVERIFY(at("person4"));
        press(Qt::Key_Up);
        press(Qt::Key_Right);
        QVERIFY(at("person1"));
        QCOMPARE(m_view->property("pointedPerson").toInt(), 1);
        press(Qt::Key_Tab);
        QVERIFY(!at("person2"));
        QCOMPARE(m_view->property("pointedPerson").toInt(), -1);
        QTest::keyClick(m_window.get(), Qt::Key_Backtab, Qt::ShiftModifier);
        QVERIFY(at("person1"));

        // As the photo lies now.
        press(Qt::Key_M);
        QCOMPARE(tool()->persons().constFirst().toMap().value(u"person"_s).toInt(), 4);
        QCOMPARE(personNames().constFirst(), u"Person A, left"_s);
        // What changes masks otherwise would have nothing to show.
        press(Qt::Key_B);
        press(Qt::Key_Delete);
        QVERIFY(tool()->search() == MaskTool::Search::Choosing && !tool()->begins());
        press(Qt::Key_Return);
        QCOMPARE(chips(), QStringList{u"Person 1"_s});
        QVERIFY(at("canvas"));
        // The second from the left is the second from the right in the file.
        const auto covered = [&](qreal x) {
            const QImage area = qobject_cast<MaskAreaLayer *>(part("maskArea"))->picture();
            return area.isNull() ? -1 : qAlpha(area.pixel(int(x * area.width()), area.height() / 2));
        };
        QTRY_VERIFY(covered(0.7) > 100 && covered(0.3) == 0);
    }

    void onlyWhoHasAMaskCanBeChosenBesideTwoSelections()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(photo(300, 200));
        openStates(R"([{"subject":{"map":"A","kind":"person"},"adjustments":{"exposure":1}},)"
                   R"({"subject":{"map":"C","kind":"person"},"adjustments":{"exposure":1}}])",
                   {u"Person 1 added, Person 2 added"_s});
        editor()->darkroom()->learnSubject(*foundSubject('a'));
        editor()->darkroom()->learnSubject(*foundSubject('c'));
        settleLayout();
        click("state1");
        QTRY_COMPARE(tool()->names().size(), 2);
        choose("showHistory");
        openMasks();
        QVERIFY(m_view->setProperty("maskShapes", true) && m_view->setProperty("persons", true)
                && m_view->setProperty("sky", true));
        QCOMPARE(rows("addMaskMenu", {"addSky", "skyProblem", "addPerson", "addAroundPerson", "personProblem"}),
                 (QStringList{u"(Sky)"_s,
                              u"The masks of a photo can be of two selections of subject, sky and persons at most. Delete one of these masks first."_s,
                              u"Person"_s, u"Everything but one person"_s}));
        tool()->add(MaskTool::Kind::Circle);
        tool()->addShape(MaskTool::Kind::Person, MaskTool::Joining::Within);
        tool()->setAnswer(personsFound({{'b', 0.1, 0.3, 0.1, 1}, {'a', 0.45, 0.6, 0.2, 0.9}, {'c', 0.7, 0.95, 0.6, 0.8}}));
        QTRY_COMPARE(tool()->search(), MaskTool::Search::Choosing);
        settleLayout();
        QCOMPARE(part("personsLimit")->property("text").toString(),
                 u"The masks of this photo are of two selections already. Only a person who has a mask can be chosen."_s);
        QVERIFY(!part("person0")->isEnabled() && part("person1")->hasActiveFocus() && part("person2")->isEnabled());
        QCOMPARE(part("personArea0")->opacity(), 0.15);
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QVERIFY(part("person1")->hasActiveFocus());
        // Who they are still shows.
        QTest::mouseMove(m_window.get(), middleOf(part("person0")));
        QTRY_COMPARE(part("personArea0")->opacity(), 1);
        click("person0");
        QTest::mouseMove(m_window.get(), onPhoto(0.2, 0.5));
        QTRY_COMPARE(part("personStage")->cursor().shape(), Qt::ArrowCursor);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, onPhoto(0.2, 0.5));
        QCOMPARE(tool()->search(), MaskTool::Search::Choosing);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, onPhoto(0.8, 0.7));
        QCOMPARE(tool()->search(), MaskTool::Search::None);
        QCOMPARE(shapes(), (QStringList{u"Circle"_s, u"Only within: Person"_s}));

        // That mask takes nobody else any more, but the sky has to go elsewhere.
        QCOMPARE(rows("uniteMenu", {"uniteSky", "uniteSkyProblem", "unitePerson", "uniteAroundPerson", "unitePersonProblem"}),
                 (QStringList{u"(Sky)"_s, u"A mask is of only one of these: the subject, the sky or one person. Add a mask of its own for this."_s,
                              u"Person"_s, u"Everything but one person"_s}));
        tool()->addShape(MaskTool::Kind::Person, MaskTool::Joining::Subtract);
        QCOMPARE(tool()->search(), MaskTool::Search::None);
        QCOMPARE(shapes().size(), 3);
    }

    void nobodyIsChosenAfterAll()
    {
        const HeldWorkers held(m_library->subjectWorker());
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("persons", true));
        QSignalSpy closed(m_view, SIGNAL(closed()));
        tool()->add(MaskTool::Kind::Gradient);
        for (const QString &by : {u"button"_s, u"escape"_s, u"undo"_s, u"key"_s, u"part"_s, u"history"_s}) {
            for (const bool isFound : {false, true}) {
                tool()->add(MaskTool::Kind::Person);
                if (isFound)
                    tool()->setAnswer(foundThree());
                QTRY_COMPARE(tool()->search(), isFound ? MaskTool::Search::Choosing : MaskTool::Search::Running);
                settleLayout();
                if (by == u"button"_s)
                    click(isFound ? "stopChoosing" : "stopSearch");
                else if (by == u"escape"_s)
                    QTest::keyClick(m_window.get(), Qt::Key_Escape);
                else if (by == u"undo"_s)
                    click("undo");
                else if (by == u"key"_s)
                    QTest::keyClick(m_window.get(), Qt::Key_Z, Qt::ControlModifier);
                else if (by == u"part"_s)
                    open(Part::Light);
                else
                    choose("showHistory");
                QVERIFY2(tool()->search() == MaskTool::Search::None && !tool()->isChoosing(), qPrintable(by));
                QVERIFY2(tool()->persons().isEmpty(), qPrintable(by));
                QCOMPARE(tool()->names().size(), 1);
                // That of a search comes all the same.
                tool()->setAnswer(foundThree());
                QCoreApplication::processEvents();
                QVERIFY2(!tool()->isChoosing(), qPrintable(by));
                if (by == u"history"_s)
                    choose("showHistory");
                open(Part::Masks);
            }
        }
        QCOMPARE(closed.size(), 0);

        // The subject is still looked for elsewhere.
        QVERIFY(m_view->setProperty("subjects", true));
        tool()->add(MaskTool::Kind::Subject);
        open(Part::Light);
        QCOMPARE(tool()->search(), MaskTool::Search::Running);

        tool()->add(MaskTool::Kind::Person);
        tool()->setAnswer(foundThree());
        QTRY_VERIFY(tool()->isChoosing());
        editor()->setKey(2);
        QVERIFY(!tool()->isChoosing() && tool()->persons().isEmpty());
    }

    void whyThereIsNobodyToChooseIsTold()
    {
        using elea::bridge::ErrorKind;
        using elea::bridge::SubjectState;
        const HeldWorkers held(m_library->subjectWorker());
        show(photo(300, 200));
        openMasks();
        QVERIFY(m_view->setProperty("persons", true) && m_view->setProperty("maskShapes", true));
        const auto toldOf = [&](const PhotoLibrary::PersonsAnswer &answer) {
            tool()->add(MaskTool::Kind::AroundPerson);
            tool()->setAnswer(answer);
            if (!QTest::qWaitFor([&] { return tool()->search() != MaskTool::Search::Running; }) || tool()->isChoosing())
                return u"nothing"_s;
            return part("searchText")->property("text").toString();
        };
        const auto failed = [](ErrorKind error) {
            return std::make_shared<const elea::bridge::PersonsAnswer>(
                elea::bridge::PersonsAnswer{SubjectState::Failed, error, elea::bridge::new_found_persons()});
        };
        QCOMPARE(toldOf(personsFound({})),
                 u"No persons were found in this photo. You can paint over somebody with the brush instead."_s);
        QCOMPARE(toldOf(personsFound({{'a', 0.1, 0.3, 0.1, 1}})),
                 u"Only one person was found in this photo. Choose “Subject” or “Background” for them instead."_s);
        for (const auto &[error, told] : {
                 std::pair{ErrorKind::SubjectsDisabled, u"Telling persons apart is turned off on this server."_s},
                 std::pair{ErrorKind::SubjectsNotReady, u"The models that tell persons apart are not on the server yet. Try again later."_s},
                 std::pair{ErrorKind::TooManySubjects, u"Too many photos are waiting to have their persons told apart. Try again in a moment."_s},
                 std::pair{ErrorKind::ServerMemoryLow, u"The server has too little free memory to tell persons apart right now. Try again later."_s},
                 std::pair{ErrorKind::SubjectFailed, u"The persons in the photo could not be looked for. Try again."_s},
                 std::pair{ErrorKind::Offline, PhotoLibrary::describeLive(PhotoLibrary::Problem::Offline)},
             })
            QCOMPARE(toldOf(failed(error)), told);
        QVERIFY(chips().isEmpty() && !part("personChoice")->isVisible());

        // Meanwhile the mask they were looked for became one of the sky.
        editor()->change([](elea::bridge::Editor &editor) { editor.use_subject(*foundSky()); });
        tool()->add(MaskTool::Kind::Circle);
        tool()->addShape(MaskTool::Kind::Person, MaskTool::Joining::Add);
        tool()->addShape(MaskTool::Kind::Sky, MaskTool::Joining::Add);
        tool()->setAnswer(foundThree());
        QTRY_COMPARE(tool()->search(), MaskTool::Search::NoRoom);
        QCOMPARE(part("searchText")->property("text").toString(),
                 u"A mask is of only one of these: the subject, the sky or one person. Add a mask of its own for this."_s);
    }

    // No server knows the photo.
    void thePersonsAreAskedFor()
    {
        show(photo(300, 200));
        openMasks();
        tool()->add(MaskTool::Kind::Person);
        QTRY_COMPARE(tool()->search(), MaskTool::Search::Failed);
        QCOMPARE(tool()->sought(), MaskTool::Kind::Person);
    }

    void aStateWithoutTheMapOfItsSubjectIsNotGoneBackTo()
    {
        show(photo(300, 200));
        openStates();
        settleLayout();
        click("state1");
        QTRY_VERIFY(!m_view->property("told").toString().isEmpty());
        QVERIFY(editor()->isPlain() && tool()->names().isEmpty());

        editor()->darkroom()->learnSubject(*foundSubject());
        click("state1");
        QTRY_COMPARE(tool()->names().size(), 1);
        QVERIFY(tool()->knowsSubject());
    }

    void goingBackToAStateIsGivenUp_data()
    {
        QTest::addColumn<QString>("by");
        for (const char *by : {"nothing", "state", "change", "undo", "save", "photo"})
            QTest::newRow(by) << QString::fromLatin1(by);
    }

    // The map of the subject is fetched meanwhile.
    void goingBackToAStateIsGivenUp()
    {
        QFETCH(const QString, by);
        show(photo(300, 200));
        openStates();
        auto *history = m_view->findChild<EditHistory *>(u"history"_s);
        QSignalSpy refused(history, &EditHistory::refused);
        const auto exposed = [](elea::bridge::Editor &editor) { editor.set_amount(LightSetting::Exposure, 0, 0.5); };
        // Once with an answer and once without.
        for (const bool isThere : {false, true}) {
            editor()->change(exposed);
            settleLayout();
            const int subject = int(titles().indexOf(u"Subject 1 added"_s));
            QVERIFY(subject > 0);
            {
                const HeldWorkers held(*m_library);
                history->choose(subject);
                if (isThere)
                    editor()->darkroom()->learnSubject(*foundSubject());
                QVERIFY(tool()->names().isEmpty());
                if (by == u"state"_s)
                    history->choose(int(titles().indexOf(u"Original"_s)));
                else if (by == u"change"_s)
                    editor()->change([](elea::bridge::Editor &editor) { editor.set_amount(LightSetting::Contrast, 0, 20); });
                else if (by == u"undo"_s)
                    editor()->undo();
                else if (by == u"save"_s)
                    editor()->save();
                else if (by == u"photo"_s)
                    editor()->setKey(2);
            }
            m_library->workers().waitForDone();
            QCoreApplication::processEvents();
            const bool goesOn = by == u"nothing"_s;
            QCOMPARE(refused.size(), goesOn ? 1 : 0);
            QCOMPARE(tool()->names().size(), goesOn && isThere ? 1 : 0);
            if (by == u"photo"_s)
                return;
        }
    }

private:
    static PhotoLibrary::SubjectAnswer foundTheSky()
    {
        return std::make_shared<const elea::bridge::SubjectAnswer>(
            elea::bridge::SubjectAnswer{elea::bridge::SubjectState::Found, elea::bridge::ErrorKind::None, foundSky()});
    }

    static PhotoLibrary::PersonsAnswer personsFound(std::initializer_list<Somebody> all)
    {
        return std::make_shared<const elea::bridge::PersonsAnswer>(elea::bridge::PersonsAnswer{
            elea::bridge::SubjectState::Found, elea::bridge::ErrorKind::None, foundPersons(all)});
    }

    // Somebody tall, somebody in the middle and somebody wide.
    static PhotoLibrary::PersonsAnswer foundThree()
    {
        return personsFound({{'a', 0.1, 0.3, 0.1, 1}, {'b', 0.45, 0.6, 0.2, 0.9}, {'c', 0.7, 0.95, 0.6, 0.8}});
    }

    // What a screen reader calls it.
    QString readOut(const char *name) const
    {
        const QAccessibleInterface *read = QAccessible::queryAccessibleInterface(part(name));
        return read ? read->text(QAccessible::Name) : QString();
    }

    QStringList personNames() const
    {
        QStringList names;
        for (int index = 0; index < tool()->persons().size(); ++index)
            names.append(readOut(qPrintable(u"person%1"_s.arg(index))));
        return names;
    }

    // On the screen, of a place in a photo that is not cropped, in parts of it.
    QPoint onPhoto(qreal x, qreal y) const
    {
        const QQuickItem *stage = part("personStage");
        return stage->mapToScene(QPointF(x * stage->width(), y * stage->height())).toPoint();
    }

    // The history with a state that has masks of a subject, the map of which is not there. A letter names a map.
    void openStates(const char *masks = R"([{"subject":{"map":"A"},"adjustments":{"exposure":1}}])",
                    const QString &title = u"Subject 1 added"_s)
    {
        openHistory();
        auto *history = m_view->findChild<EditHistory *>(u"history"_s);
        const QByteArray plain = R"({"mirrored":false,"quarterTurns":0,"straighten":0,"crop":{"left":0,"top":0,"width":1,"height":1})";
        const QByteArray masked = plain + R"(,"masks":)"
            + QByteArray(masks).replace(R"("A")", '"' + QByteArray(64, 'a') + '"').replace(R"("C")", '"' + QByteArray(64, 'c') + '"')
            + '}';
        const QByteArray entries = R"([{"id":1,"action":"edited","author":null,"createdAt":"2026-12-01T10:00:00Z","edit":)"
            + masked + R"(,"steps":[],"undone":true},{"id":2,"action":"undone","author":null,"createdAt":"2026-12-02T10:00:00Z",)"
            + R"("edit":null,"steps":[],"undone":false}])";
        history->setResult({elea::bridge::ErrorKind::None, {},
                            elea::bridge::history_of({entries.constData(), size_t(entries.size())}, 300, 200)});
        QCOMPARE(titles(), (QStringList{u"Undone"_s, title, u"Original"_s}));
    }

    // What of these there is in the menu of the plus or in one that it leads to: the words of each, in brackets where it
    // cannot be chosen.
    QStringList rows(const char *menuName, std::initializer_list<const char *> names)
    {
        settleLayout();
        click("addMask");
        auto *all = m_view->findChild<QObject *>(u"addMaskMenu"_s);
        auto *menu = m_view->findChild<QObject *>(QString::fromLatin1(menuName));
        const auto isOpened = [](const QObject *menu) { return menu->property("opened").toBool(); };
        if (!all || !menu || !QTest::qWaitFor([&] { return isOpened(all); }))
            return {u"no menu"_s};
        if (menu != all)
            QMetaObject::invokeMethod(menu, "open");
        if (!QTest::qWaitFor([&] { return isOpened(menu); }))
            return {u"no menu"_s};
        QStringList rows;
        for (const char *name : names) {
            const QQuickItem *row = item(name);
            const QString text = row->property("text").toString();
            if (row->isVisible())
                rows.append(row->isEnabled() ? text : u"(%1)"_s.arg(text));
        }
        QMetaObject::invokeMethod(all, "close");
        if (!QTest::qWaitFor([all] { return !all->property("visible").toBool(); }))
            return {u"still open"_s};
        return rows;
    }
};

QTEST_MAIN(TestEditorFinds)
#include "tst_editorfinds.moc"
