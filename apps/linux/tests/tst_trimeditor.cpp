#include "filmstrip.h"
#include "trimdraft.h"
#include "trimhistory.h"

#include <QAccessible>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <cmath>
#include <memory>
#include <utility>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;
using elea::bridge::TrimState;

namespace {

using Range = std::pair<qint64, qint64>;

constexpr quint64 kWhole = 10'000;

} // namespace

// The editor over a video that nobody can play, which it does without.
class TestTrimEditor : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
    }

    void init()
    {
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1000, 700);
        QQmlComponent component(m_engine.get());
        component.setData("import Elea\nTrimEditorView { width: 1000; height: 700 }", {});
        m_view.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_view, qPrintable(component.errorString()));
        m_view->setParentItem(m_window->contentItem());
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
        m_window->requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(m_window.get()));
        m_view->forceActiveFocus();
        show({kWhole, TrimState::None, 0, 0, 0});
    }

    void cleanup()
    {
        m_view.reset();
        m_window.reset();
    }

    void setsTheEndsWhereItIsByKeys()
    {
        press(Qt::Key_Right, Qt::ShiftModifier);
        press(Qt::Key_Right, Qt::ShiftModifier);
        press(Qt::Key_Left);
        QCOMPARE(place(), 1900);
        press(Qt::Key_I);
        QCOMPARE(range(), Range(1900, 10'000));
        for (int second = 0; second < 3; ++second)
            press(Qt::Key_Right, Qt::ShiftModifier);
        press(Qt::Key_O);
        QCOMPARE(range(), Range(1900, 4900));
        QCOMPARE(text("kept"), u"0:01.9 – 0:04.9"_s);
        QCOMPARE(text("length"), u"·  0:03.0 of 0:10.0"_s);
        press(Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(range(), Range(1900, 10'000));
        // The picture at the end that moved is shown.
        QCOMPARE(place(), 10'000);
        press(Qt::Key_Z, Qt::ControlModifier | Qt::ShiftModifier);
        QCOMPARE(range(), Range(1900, 4900));
        press(Qt::Key_Z, Qt::ControlModifier);
        press(Qt::Key_Y, Qt::ControlModifier);
        QCOMPARE(range(), Range(1900, 4900));
    }

    void staysWithinTheVideo()
    {
        press(Qt::Key_Left);
        QCOMPARE(place(), 0);
        for (int second = 0; second < 12; ++second)
            press(Qt::Key_Right, Qt::ShiftModifier);
        QCOMPARE(place(), 10'000);
    }

    void theHandlesNeedNoDragging()
    {
        auto *start = part("start");
        auto *end = part("end");
        start->forceActiveFocus(Qt::TabFocusReason);
        press(Qt::Key_Right);
        QCOMPARE(range(), Range(100, 10'000));
        press(Qt::Key_Right, Qt::ShiftModifier);
        QCOMPARE(range(), Range(1100, 10'000));
        QCOMPARE(place(), 1100);
        press(Qt::Key_Tab);
        QVERIFY(end->hasActiveFocus());
        press(Qt::Key_Left, Qt::ShiftModifier);
        press(Qt::Key_Left);
        QCOMPARE(range(), Range(1100, 8900));
        QCOMPARE(place(), 8900);

        const auto tells = [](QQuickItem *handle) {
            const QAccessibleInterface *told = QAccessible::queryAccessibleInterface(handle);
            return QStringList{told->text(QAccessible::Name), told->text(QAccessible::Description)};
        };
        QCOMPARE(tells(start), (QStringList{u"Start"_s, u"0:01.1"_s}));
        QCOMPARE(tells(end), (QStringList{u"End"_s, u"0:08.9"_s}));
        QCOMPARE(tells(part("place")), (QStringList{u"Place in the video"_s, u"0:08.9"_s}));
    }

    void aHandleGoesWithThePointerAndNotToIt()
    {
        // Beside the line, where it can be taken.
        const QPointF from = part("end")->mapToScene({10, 30});
        const double second = secondWidth();
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, from.toPoint());
        QCOMPARE(range(), Range(0, 10'000));
        for (int step = 1; step <= 30; ++step)
            QTest::mouseMove(m_window.get(), (from - QPointF(step * second / 10, 0)).toPoint());
        QVERIFY2(std::abs(range().second - 7000) < 200, qPrintable(QString::number(range().second)));
        QCOMPARE(place(), range().second);
        // Not over the other one.
        QTest::mouseMove(m_window.get(), (part("start")->mapToScene({-10, 30})).toPoint());
        QCOMPARE(range(), Range(0, 1000));
        QTest::mouseMove(m_window.get(), QPoint(990, int(from.y())));
        QCOMPARE(range(), Range(0, 10'000));
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, QPoint(990, int(from.y())));
        QCOMPARE(range(), Range(0, 10'000));
    }

    void thePicturesGoWhereOnePresses()
    {
        const QPointF at = part("start")->mapToScene({1, 30}) + QPointF(4 * secondWidth(), 0);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, at.toPoint());
        QVERIFY2(std::abs(place() - 4000) < 50, qPrintable(QString::number(place())));
        QCOMPARE(range(), Range(0, 10'000));
    }

    void asksBeforeItDiscardsChanges()
    {
        const QSignalSpy closed(m_view.get(), SIGNAL(closed()));
        press(Qt::Key_Right, Qt::ShiftModifier);
        press(Qt::Key_I);
        press(Qt::Key_Escape);
        auto *dialog = m_view->findChild<QObject *>(u"discardDialog"_s);
        QTRY_VERIFY(dialog->property("opened").toBool());
        QCOMPARE(closed.count(), 0);
        press(Qt::Key_Escape);
        QTRY_VERIFY(!dialog->property("visible").toBool());
        QCOMPARE(range(), Range(1000, 10'000));
        press(Qt::Key_Z, Qt::ControlModifier);
        press(Qt::Key_Escape);
        QCOMPARE(closed.count(), 1);
    }

    void staysOpenWhenItCannotBeSaved()
    {
        const QSignalSpy closed(m_view.get(), SIGNAL(closed()));
        const QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        press(Qt::Key_Right, Qt::ShiftModifier);
        press(Qt::Key_I);
        press(Qt::Key_S, Qt::ControlModifier);
        QCOMPARE(failed.count(), 1);
        QCOMPARE(closed.count(), 0);
        QVERIFY(draft()->isUnsaved());
    }

    void showsAllOfTheVideoAgain()
    {
        show({kWhole, TrimState::Ready, 2000, 5000, 420});
        QCOMPARE(place(), 0);
        QVERIFY(text("delay").contains(u"0.4 s"_s));
        const double at = part("strip")->mapToScene({}).y();
        QVERIFY(QMetaObject::invokeMethod(m_view->findChild<QObject *>(u"showWhole"_s), "triggered"));
        QCOMPARE(range(), Range(0, 10'000));
        QCOMPARE(text("delay"), QString());
        m_window->grabWindow();
        QCOMPARE(part("strip")->mapToScene({}).y(), at);
        QVERIFY(!m_view->findChild<QObject *>(u"showWhole"_s)->property("enabled").toBool());
    }

    void theHistoryIsReachedByKeys()
    {
        press(Qt::Key_H);
        QVERIFY(part("historyPanel")->isVisible());
        auto *history = m_view->findChild<TrimHistory *>(u"history"_s);
        QTRY_VERIFY(!history->isLoading());
        QVERIFY(part("historyProblem")->isVisible());
        elea::bridge::TrimHistory answer{};
        answer.versions.push_back({1, elea::bridge::TrimStep::Trimmed, "Anna", 1'796'119'200, 2000, 5000, false});
        history->setResult(answer);
        QVERIFY(!part("historyProblem")->isVisible());
        m_window->grabWindow();
        QVERIFY(part("state0")->hasActiveFocus());
        QVERIFY(part("state1")->property("current").toBool());
        press(Qt::Key_Return);
        QCOMPARE(range(), Range(2000, 5000));
        press(Qt::Key_H);
        QVERIFY(!part("historyPanel")->isVisible());
        press(Qt::Key_Right);
        QCOMPARE(place(), 2100);
    }

    void saysThatAVideoOfUnknownLengthCannotBeTrimmed()
    {
        show({});
        QVERIFY(part("problem")->isVisible());
        QVERIFY(!part("strip")->isVisible());
        QVERIFY(!part("save")->isEnabled());
        press(Qt::Key_I);
        QCOMPARE(range(), Range(0, 0));
        const QSignalSpy closed(m_view.get(), SIGNAL(closed()));
        press(Qt::Key_Escape);
        QCOMPARE(closed.count(), 1);
    }

    void hidesWhatItLiesOn()
    {
        m_window->setColor(Qt::red);
        const QImage picture = m_window->grabWindow();
        for (int y = 0; y < picture.height(); y += 20) {
            for (int x = 0; x < picture.width(); x += 20)
                QVERIFY2(picture.pixelColor(x, y) != Qt::red, qPrintable(u"%1, %2"_s.arg(x).arg(y)));
        }
    }

    void asManyPicturesFillTheStripAsFit()
    {
        QCOMPARE(FilmStrip::countFor(16, {1920, 1080}), 9);
        QCOMPARE(FilmStrip::countFor(16, {1080, 1920}), 24);
        QCOMPARE(FilmStrip::countFor(1, {4000, 100}), 1);
        QCOMPARE(FilmStrip::countFor(16, {}), 1);
        FilmStrip strip;
        strip.setShape(16);
        strip.setSource(QUrl::fromLocalFile(m_directory.filePath(u"none.mp4"_s)));
        QTest::qWait(100);
        QCOMPARE(strip.rowCount(), 0);
    }

private:
    TrimDraft *draft() const { return m_view->findChild<TrimDraft *>(u"draft"_s); }
    Range range() const { return {draft()->start(), draft()->end()}; }
    qint64 place() const { return m_view->property("place").toLongLong(); }
    QString text(const char *name) const { return part(name)->property("text").toString(); }

    // How far apart the seconds of the video are on the strip.
    double secondWidth() const
    {
        const double wide = part("end")->mapToScene({}).x() - part("start")->mapToScene({}).x();
        return wide / (double(range().second - range().first) / 1000);
    }

    void show(const elea::bridge::Trimming &trimming)
    {
        draft()->setTrimming(7, trimming);
        // Laid out, as before a frame.
        m_window->grabWindow();
    }

    void press(Qt::Key key, Qt::KeyboardModifiers modifiers = {})
    {
        QTest::keyClick(m_window.get(), key, modifiers);
    }

    QQuickItem *part(const char *name) const
    {
        const QString wanted = QString::fromLatin1(name);
        QList<QQuickItem *> items{m_view.get()};
        for (qsizetype i = 0; i < items.size(); ++i) {
            if (items[i]->objectName() == wanted)
                return items[i];
            items.append(items[i]->childItems());
        }
        qFatal("No %s", name);
    }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_view;
};

QTEST_MAIN(TestTrimEditor)
#include "tst_trimeditor.moc"
