#include "assets.h"
#include "guestdesk.h"
#include "guestfiles.h"
#include "guestlists.h"
#include "heldworkers.h"
#include "photolibrary.h"
#include "screenreader.h"
#include "selection.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;
using elea::bridge::GuestDuplicate;
using elea::bridge::GuestFileState;

namespace {

constexpr GuestSample kVideo{.state = GuestFileState::Ready, .durationMs = 62'000, .duplicate = GuestDuplicate::Same, .seconds = 90'000};
constexpr GuestSample kChecking{.state = GuestFileState::Checking, .durationMs = 0, .duplicate = GuestDuplicate::None, .seconds = 90'000};
constexpr GuestSample kUnreadable{.state = GuestFileState::Unreadable, .durationMs = 0, .duplicate = GuestDuplicate::None, .seconds = 90'000};

} // namespace

class TestGuestsPage : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        m_directory = std::make_unique<QTemporaryDir>();
        QVERIFY(m_directory->isValid());
        // The library the views reach as a singleton. Nobody is signed in to it, so it refuses everything.
        m_library = std::make_unique<PhotoLibrary>(m_directory->filePath(u"data"_s), m_directory->filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1200, 800);
        QQmlComponent component(m_engine.get());
        component.setData("import Elea\nShell { width: 1200; height: 800; focus: true }", {});
        m_shell.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_shell, qPrintable(component.errorString()));
        m_shell->setParentItem(m_window->contentItem());
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
        m_window->requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(m_window.get()));
        m_desk = m_shell->findChild<GuestDesk *>();
        QVERIFY(m_desk);
    }

    void cleanup()
    {
        m_shell.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void isInTheDockWhileThereIsSomething()
    {
        // As with a server that knows no guests, or before it told.
        QTest::keyClick(m_window.get(), Qt::Key_7, Qt::ControlModifier);
        QVERIFY(!isGuests());
        QCOMPARE(m_shell->property("destinations").toList().size(), 6);

        m_desk->setSummary({true, true, 0, 0});
        QCOMPARE(m_shell->property("destinations").toList().size(), 7);
        QVERIFY(!shows(m_shell.get(), u"3"_s));
        m_desk->setSummary({true, true, 3, 0});
        QTRY_VERIFY(shows(m_shell.get(), u"3"_s));
        QTRY_VERIFY(tips().contains(u"From guests, 3 waiting (Ctrl+7)"_s));

        QTest::keyClick(m_window.get(), Qt::Key_7, Qt::ControlModifier);
        QTRY_VERIFY(isGuests());
        QVERIFY(!item(u"backButton"_s)->isVisible());
        QTRY_VERIFY(!files()->loading());
        trust();

        // An administrator turned it off, and nothing is left: nobody is thrown out.
        fill({});
        m_desk->setSummary({true, false, 0, 0});
        QCOMPARE(m_shell->property("destinations").toList().size(), 7);
        QTRY_COMPARE(text(u"absenceText"_s), u"Guests can’t add photos on this server. An administrator can allow it."_s);
        QTest::keyClick(m_window.get(), Qt::Key_1, Qt::ControlModifier);
        QTRY_COMPARE(m_shell->property("destinations").toList().size(), 6);
        QVERIFY(!isGuests());
    }

    void goesBackToWhereItWasOpened()
    {
        open();
        QVERIFY(item(u"backButton"_s)->isVisible());
        // Once is enough.
        QMetaObject::invokeMethod(m_shell.get(), "openGuests");
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!isGuests());
    }

    void showsWhoSentWhatAsItIsWritten()
    {
        open();
        const QByteArray longName(120, 'W');
        fill({{"<b>Mia</b> & Co\u202e", "Lake & <i>Sea</i>", "Party", {{}, kVideo}}, {longName.constData(), nullptr, "", {{}}}});
        QTRY_COMPARE(headings().size(), 2);
        const auto lines = [this](qsizetype index) {
            QStringList texts;
            for (const auto &name : {u"guestName"_s, u"guestAlbum"_s, u"guestTimes"_s})
                texts.append(headings()[index]->findChild<QQuickItem *>(name)->property("text").toString());
            return texts;
        };
        QCOMPARE(lines(0)[0], u"<b>Mia</b> & Co\u202e (guest)"_s);
        QCOMPARE(lines(0)[1], u"For Lake & <i>Sea</i>  ·  through “Party”"_s);
        QCOMPARE(lines(1)[1], u"The album no longer exists"_s);
        const auto *name = headings()[1]->findChild<QQuickItem *>(u"guestName"_s);
        QVERIFY(name->width() < m_window->width() - 60);
        QVERIFY(name->property("truncated").toBool());
        QCOMPARE(name->property("textFormat").toInt(), int(Qt::PlainText));
        QVERIFY(!item(u"waitingChoice"_s)->isVisible());
    }

    void picksAndSaysWhatStays()
    {
        open();
        fill({{"Mia", "Lake", "", {{}, kVideo, kChecking}}, {"Ben", "Lake", "", {kUnreadable, {}}}});
        QTRY_COMPARE(headings().size(), 2);
        QVERIFY(!item(u"decisions"_s)->isVisible());

        click(headings()[0]->findChild<QQuickItem *>(u"pickAllButton"_s));
        QCOMPARE(picked()->count(), 3);
        QTRY_VERIFY(item(u"acceptAction"_s)->isVisible());
        QVERIFY(item(u"acceptAction"_s)->isEnabled() && item(u"refuseAction"_s)->isEnabled());
        QVERIFY(!item(u"restoreAction"_s)->isVisible() && !item(u"moreAction"_s)->isVisible());
        QCOMPARE(text(u"decisionNote"_s), u"Stays here: 1 still being checked"_s);
        QCOMPARE(m_shell->property("picking").toBool(), true);

        // Of what cannot be read there is nothing to take in.
        picked()->clear();
        QVERIFY(!item(u"acceptAction"_s)->isEnabled() && !item(u"refuseAction"_s)->isEnabled());
        picked()->toggle(3);
        QVERIFY(!item(u"acceptAction"_s)->isEnabled() && item(u"refuseAction"_s)->isEnabled());
        QCOMPARE(text(u"decisionNote"_s), u"The server can’t read this file, so it can only be declined."_s);

        QTest::keyClick(m_window.get(), Qt::Key_A, Qt::ControlModifier);
        QCOMPARE(picked()->count(), 5);
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QVERIFY(!picked()->active());
        QVERIFY(isGuests());
    }

    void decidesFromTheKeyboard()
    {
        open();
        fill({{"Mia", "Lake", "", {{}, kChecking}}});
        QSignalSpy failed(m_desk, &GuestDesk::failed);
        // Nothing is chosen.
        QTest::keyClick(m_window.get(), Qt::Key_A);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QVERIFY(!m_desk->busy());
        picked()->selectAll();
        {
            const HeldWorkers held(*m_library);
            QTest::keyClick(m_window.get(), Qt::Key_A);
            QTRY_VERIFY(m_desk->busy());
            QVERIFY2(!item(u"acceptAction"_s)->isEnabled(), "the decision before comes first");
        }
        QTRY_COMPARE(failed.size(), 1);
        QTRY_VERIFY(item(u"refuseAction"_s)->isEnabled());
        QCOMPARE(picked()->count(), 2);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QTRY_COMPARE(failed.size(), 2);
    }

    void picksOnWhatIsLeftOrStops()
    {
        open();
        fill({{"Mia", "Lake", "", {{}, {}, kChecking}}});
        picked()->selectAll();
        // Taken in, and what is not ready stays.
        fill({{"Mia", "Lake", "", {kChecking}}});
        QCOMPARE(picked()->count(), 1);
        QVERIFY(picked()->active());
        fill({});
        QTRY_VERIFY(!picked()->active());
        QTRY_COMPARE(text(u"absenceTitle"_s), u"Nothing waits for you"_s);
        // Who only begins to pick is not stopped by news.
        fill({{"Mia", "Lake", "", {{}}}});
        picked()->setActive(true);
        fill({{"Mia", "Lake", "", {{}, {}}}});
        QCoreApplication::processEvents();
        QVERIFY(picked()->active());
    }

    void asksBeforeItDeletes()
    {
        open();
        m_desk->setSummary({true, true, 0, 2});
        fill({});
        // Once they are laid out.
        QTRY_VERIFY(item(u"refusedChoice"_s)->x() > 0 && item(u"intro"_s)->height() > item(u"refusedChoice"_s)->height());
        click(item(u"refusedChoice"_s));
        QTRY_COMPARE(files()->filter(), GuestFiles::Filter::Refused);
        QTRY_VERIFY(!files()->loading());
        trust();
        fill({{"Mia", "Lake", "", {{}, {}}}});
        // One may go before the user looked.
        QVERIFY(text(u"guestsNote"_s).startsWith(u"What you declined can be put back"_s));
        picked()->selectAll();
        QTRY_VERIFY(item(u"restoreAction"_s)->isVisible());
        QVERIFY(!item(u"acceptAction"_s)->isVisible() && !item(u"refuseAction"_s)->isVisible());
        QSignalSpy asked(m_desk, &GuestDesk::busyChanged);
        QTest::keyClick(m_window.get(), Qt::Key_A);
        QVERIFY(asked.isEmpty());

        auto *dialog = page()->findChild<QObject *>(u"deleteDialog"_s);
        QVERIFY(dialog);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QTRY_VERIFY(dialog->property("opened").toBool());
        QVERIFY(asked.isEmpty());
        QCOMPARE(dialog->property("title").toString(), u"Delete 2 item(s) permanently?"_s);
        QMetaObject::invokeMethod(dialog, "reject");
        QTRY_VERIFY(!dialog->property("visible").toBool());
        QVERIFY(asked.isEmpty());
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QTRY_VERIFY(dialog->property("opened").toBool());
        QSignalSpy failed(m_desk, &GuestDesk::failed);
        QMetaObject::invokeMethod(dialog, "accept");
        QTRY_COMPARE(failed.size(), 1);
    }

    void aScreenReaderHearsWhoSentWhat()
    {
        open();
        fill({{"<b>Mia</b>", "Lake", "Party", {{}, kChecking}}});
        const ScreenReader reader;
        item(u"timeline"_s)->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        const QStringList heard = ScreenReader::takeHeard();
        QCOMPARE(heard.size(), 2);
        QVERIFY2(heard[0].startsWith(u"Photo, <b>Mia</b> (guest), "_s) && heard[0].endsWith(u", 1 of 2"_s), qPrintable(heard[0]));
        QVERIFY(heard[0].contains(page()->findChild<Assets *>()->longDateText(0)));
        QVERIFY2(heard[1].contains(files()->fileOf(kFirstGuestKey + 1)[u"note"_s].toString()), qPrintable(heard[1]));
    }

    void looksAtOneAfterTheOther()
    {
        open();
        fill({{"Mia", "Lake", "Party", {{}, kVideo, kChecking, kUnreadable}}});
        auto *viewer = item(u"viewer"_s);
        item(u"timeline"_s)->setProperty("selectedIndex", 0);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_VERIFY(viewer->isVisible());
        QCOMPARE(m_shell->property("viewing").toBool(), true);
        QCOMPARE(text(u"viewedGuest"_s), u"Mia (guest)"_s);
        QVERIFY(text(u"viewedAlbum"_s).startsWith(u"For Lake  ·  through “Party”  ·  "_s));
        QTRY_VERIFY(item(u"acceptAction"_s)->isEnabled());
        QCOMPARE(text(u"decisionNote"_s), QString());
        // Nothing of the library is known of it.
        QCOMPARE(viewer->property("knowsOriginal").toBool(), false);

        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QCOMPARE(text(u"decisionNote"_s),
                 u"You already have this  ·  1:02  ·  You can play the video once you accept it, or now in the browser."_s);
        QCOMPARE(viewer->property("video").toBool(), false);
        QVERIFY(viewer->findChild<QObject *>(u"full"_s)->property("source").toUrl().isValid());

        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QCOMPARE(text(u"missingNote"_s), u"Still being checked. You can accept it in a moment."_s);
        QVERIFY(!item(u"acceptAction"_s)->isEnabled() && item(u"refuseAction"_s)->isEnabled());
        QVERIFY(viewer->findChild<QObject *>(u"full"_s)->property("source").toUrl().isEmpty());
        // The server got through with it.
        fill({{"Mia", "Lake", "Party", {{}, kVideo, {}, kUnreadable}}});
        QTRY_COMPARE(text(u"missingNote"_s), QString());
        QTRY_VERIFY(item(u"acceptAction"_s)->isEnabled());

        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QCOMPARE(text(u"missingNote"_s), u"The server can’t read this file, so it can only be declined."_s);
        // Decided about, here or elsewhere: the one before takes its place, and in the end there is none.
        fill({{"Mia", "Lake", "Party", {{}, kVideo, {}}}});
        QCOMPARE(viewer->property("key").toString(), QString::number(kFirstGuestKey + 2));
        fill({});
        QTRY_VERIFY(!viewer->isVisible());
        QTRY_VERIFY(item(u"absence"_s)->isVisible());
    }

    void decidesNothingWithoutTheServer()
    {
        open();
        fill({{"Mia", "Lake", "", {{}}}});
        picked()->selectAll();
        QTRY_VERIFY(item(u"acceptAction"_s)->isEnabled());
        page()->setProperty("trouble", int(PhotoLibrary::Problem::Offline));
        QVERIFY(!item(u"acceptAction"_s)->isEnabled() && !item(u"refuseAction"_s)->isEnabled());
        QCOMPARE(text(u"decisionNote"_s), u"This needs the server, which can’t be reached right now."_s);
        QSignalSpy asked(m_desk, &GuestDesk::busyChanged);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QVERIFY(asked.isEmpty());

        // What was told before may be decided about elsewhere by now.
        trust();
        auto list = guestList({{"Mia", "Lake", "", {{}}}});
        list.is_current = false;
        files()->setList(list);
        QVERIFY(!item(u"refuseAction"_s)->isEnabled());
    }

    void saysWhyNothingIsThere()
    {
        open();
        // Nobody is signed in, so the server does not tell.
        page()->setProperty("trouble", int(PhotoLibrary::Problem::Offline));
        QTRY_COMPARE(text(u"absenceTitle"_s), u"Not loaded yet"_s);
        QVERIFY(item(u"againButton"_s)->isVisible());
        trust();
        // On its way.
        QTRY_COMPARE(text(u"absenceTitle"_s), QString());
        fill({});
        QTRY_COMPARE(text(u"absenceTitle"_s), u"Nothing waits for you"_s);
        QVERIFY(!item(u"againButton"_s)->isVisible());
        files()->setFilter(GuestFiles::Filter::Refused);
        fill({});
        QCOMPARE(text(u"absenceTitle"_s), u"Nothing declined"_s);
    }

    void tellsWhatCameOfIt_data()
    {
        QTest::addColumn<GuestDesk::Decision>("decision");
        QTest::addColumn<QString>("albums");
        QTest::addColumn<QString>("text");
        using Decision = GuestDesk::Decision;
        QTest::newRow("accepted") << Decision::Accept << u"Lake %1"_s << u"2 item(s) added to Lake %1."_s;
        QTest::newRow("album gone") << Decision::Accept << QString() << u"2 item(s) added to your library."_s;
        QTest::newRow("refused") << Decision::Refuse << QString() << u"2 item(s) declined."_s;
        QTest::newRow("restored") << Decision::Restore << QString() << u"2 item(s) put back."_s;
        QTest::newRow("deleted") << Decision::Delete << QString() << u"2 item(s) deleted permanently."_s;
    }

    void tellsWhatCameOfIt()
    {
        QFETCH(const GuestDesk::Decision, decision);
        QFETCH(const QString, albums);
        QFETCH(const QString, text);
        // Also once its page is gone.
        emit m_desk->done(decision, {u"file-0"_s, u"file-1"_s}, albums);
        auto *message = m_shell->findChild<QQuickItem *>(u"message"_s);
        QTRY_VERIFY(message->isVisible());
        QCOMPARE(message->property("text").toString(), text);
        const bool undoable = decision == GuestDesk::Decision::Refuse;
        QCOMPARE(message->property("action").toString(), undoable ? u"Undo"_s : QString());
        // The answer may be in as soon as the key is let go.
        QSignalSpy asked(m_desk, &GuestDesk::busyChanged);
        QTest::keyClick(m_window.get(), Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(!asked.isEmpty(), undoable);
        QTRY_VERIFY(!m_desk->busy());
    }

    void tellsWhyItDidNotWork()
    {
        auto *message = m_shell->findChild<QQuickItem *>(u"message"_s);
        const auto told = [&](PhotoLibrary::Problem problem, bool known) {
            emit m_desk->failed(problem, {}, known);
            return message->property("text").toString();
        };
        QCOMPARE(told(PhotoLibrary::Problem::GuestFilesGone, true),
                 u"Some of these were decided on already. The list is up to date now."_s);
        QCOMPARE(told(PhotoLibrary::Problem::GuestFilesNotReady, true),
                 u"Some of these are still being checked. Try again in a moment."_s);
        QCOMPARE(told(PhotoLibrary::Problem::Offline, true),
                 u"The server’s answer got lost. What you see now is what it has."_s);
        QCOMPARE(told(PhotoLibrary::Problem::Offline, false),
                 u"The server can’t be reached. Whether it got this shows here once it is back."_s);
    }

private:
    QQuickItem *page() const { return m_shell->property("page").value<QQuickItem *>(); }
    bool isGuests() const { return page()->findChild<GuestFiles *>() != nullptr; }
    GuestFiles *files() const { return page()->findChild<GuestFiles *>(); }
    Selection *picked() const { return page()->findChild<Selection *>(); }

    QQuickItem *item(const QString &name) const
    {
        auto *item = page()->findChild<QQuickItem *>(name);
        if (!item)
            qFatal("no %s on the page", qPrintable(name));
        return item;
    }

    QString text(const QString &name) const { return item(name)->property("text").toString(); }

    static QList<QQuickItem *> below(QQuickItem *item)
    {
        QList<QQuickItem *> all{item};
        for (QQuickItem *child : item->childItems())
            all.append(below(child));
        return all;
    }

    static bool shows(QQuickItem *root, const QString &text)
    {
        return std::ranges::any_of(below(root), [&](const QQuickItem *item) {
            return item->isVisible() && item->property("text").toString() == text;
        });
    }

    QStringList tips() const
    {
        QStringList tips;
        for (const QQuickItem *item : below(m_shell.get()))
            tips.append(item->property("tip").toString());
        return tips;
    }

    // In the order they stand in.
    QList<QQuickItem *> headings() const
    {
        QList<QQuickItem *> found;
        for (QQuickItem *item : below(page())) {
            if (item->objectName() == u"guestHeading"_s && item->isVisible())
                found.append(item);
        }
        std::ranges::sort(found, {}, &QQuickItem::y);
        return found;
    }

    void click(QQuickItem *item)
    {
        const QPointF middle = item->mapToScene(QPointF(item->width() / 2, item->height() / 2));
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middle.toPoint());
    }

    void open()
    {
        QMetaObject::invokeMethod(m_shell.get(), "openGuests");
        QTRY_VERIFY(isGuests() && page()->property("current").toBool());
        // What the page asked for by itself was refused, as nobody is signed in.
        QTRY_VERIFY(!files()->loading());
        trust();
    }

    // As with a server that answers.
    void trust() { page()->setProperty("trouble", int(PhotoLibrary::Problem::None)); }

    void fill(const QList<GuestSampleBatch> &batches)
    {
        const auto list = guestList(batches);
        rust::Vec<elea::bridge::AssetRow> rows;
        for (const auto &file : list.files) {
            rows.push_back({file.key, 1'797'681'600, -qint64(file.batch) * 86'400, 1.5F, 0x808080, file.is_video ? 2U : 0U,
                            quint32(file.duration_ms), quint32(file.state), 0});
        }
        files()->setList(list);
        page()->findChild<Assets *>()->setRows(rows);
    }

    std::unique_ptr<QTemporaryDir> m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_shell;
    GuestDesk *m_desk = nullptr;
};

QTEST_MAIN(TestGuestsPage)
#include "tst_guestspage.moc"
