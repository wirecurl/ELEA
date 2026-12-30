#include "assets.h"
#include "photolibrary.h"
#include "recognition.h"
#include "screenreader.h"
#include "timelineitem.h"
#include "selection.h"

#include <QLocale>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

using elea::bridge::CollectionsState;

QList<QQuickItem *> visibleItems(QQuickItem *root)
{
    QList<QQuickItem *> found;
    QList<QQuickItem *> open{root};
    while (!open.isEmpty()) {
        QQuickItem *item = open.takeFirst();
        if (!item->isVisible())
            continue;
        found.append(item);
        open.append(item->childItems());
    }
    return found;
}

} // namespace

// Taking photos out of what they were recognised as, on the page of a collection and with the dialog.
class TestContentActions : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QLocale::setDefault(QLocale(QLocale::English, QLocale::UnitedKingdom));
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        // What it reads itself comes before what a test says.
        QTRY_COMPARE(m_library->collectionsState(), PhotoLibrary::Collections::Known);
        m_library->setCollections({CollectionsState::Known, true, true, {}});
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1200, 800);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void onlyWhereACollectionIsOfItAPhotoIsTakenOut()
    {
        openShell();
        const auto offers = [this](const QString &id) {
            setCollection(id);
            const auto *action = item(u"denyContentAction"_s);
            return action->isVisible() ? action->property("tip").toString() : QString();
        };
        page()->findChild<Selection *>()->toggle(0);
        QTRY_VERIFY(item(u"favoriteAction"_s)->isVisible());
        QCOMPARE(offers(u"selfies"_s), QString());
        QCOMPARE(offers(u"documents"_s), u"Not a document"_s);
        QCOMPARE(offers(u"receipts"_s), u"Not a receipt"_s);
        QCOMPARE(offers(u"handwriting"_s), u"No handwriting"_s);
        QCOMPARE(offers(u"illustrations"_s), u"Not an illustration"_s);
        QVERIFY2(!item(u"favoriteAction"_s)->isVisible(), "the bar holds no more than four");
        QCOMPARE(offers(u"qrCodes"_s), QString());

        m_library->setCollections({CollectionsState::Known, false, true, {}});
        QCOMPARE(offers(u"receipts"_s), QString());
    }

    void aCollectionIsNotEmptyBeforeThatIsCertain()
    {
        openShell();
        page()->findChild<Assets *>()->setRows({});
        setCollection(u"receipts"_s);
        page()->findChild<Assets *>()->setRows({});
        auto *recognition = page()->findChild<Recognition *>();
        QVERIFY(recognition);
        using State = elea::bridge::RecognitionState;
        const auto say = [&](State state) {
            recognition->setProgress({elea::bridge::ErrorKind::None, {}, true, {state, 1, 5}, {state, 1, 5}});
        };
        say(State::Working);
        QTRY_VERIFY(shows(u"Nothing found so far"_s));
        QVERIFY(shows(u"1 of 5 photos looked at so far."_s) && !shows(u"Nothing here"_s));
        say(State::Complete);
        QTRY_VERIFY(shows(u"Nothing here"_s));
        m_library->setCollections({CollectionsState::Known, true, false, {}});
        QTRY_VERIFY(shows(u"Not loaded yet"_s));
        QVERIFY(!shows(u"Nothing here"_s));
    }

    void aNoteStandsAboveWhatWasFound()
    {
        openShell();
        setCollection(u"receipts"_s);
        QTRY_VERIFY(page()->findChild<Recognition *>());
        page()->findChild<Assets *>()->setRows(rows());
        const elea::bridge::Recognition half{elea::bridge::RecognitionState::Working, 1, 5};
        page()->findChild<Recognition *>()->setProgress({elea::bridge::ErrorKind::None, {}, true, half, half});
        const auto *note = item(u"pageNote"_s);
        QTRY_VERIFY(note->isVisible());
        QCOMPARE(note->property("text").toString(), u"1 of 5 photos looked at so far."_s);
        const auto monthTop = [this] {
            const QList<QQuickItem *> all = visibleItems(page());
            const auto month = std::ranges::find(all, u"monthHeading"_s, &QObject::objectName);
            return month == all.end() ? 0.0 : (*month)->mapToScene({}).y();
        };
        QTRY_VERIFY2(note->mapToScene({0, note->height()}).y() <= monthTop(), "the month has its place below");
        QVERIFY(note->mapToScene({}).y() > 0);

        rust::Vec<elea::bridge::AssetRow> many;
        for (int i = 0; i < 200; ++i)
            many.push_back({100 + i, 1'714'572'300 - i, 1'714'572'300 - i, 1.5F, 0x808080, 0, 0, 0, 0});
        page()->findChild<Assets *>()->setRows(many);
        auto *timeline = page()->findChild<TimelineItem *>();
        QTRY_VERIFY(note->isVisible() && note->mapToScene({}).y() > 0);
        const qreal gap = timeline->tileRect(0).y() - note->y();
        timeline->scrollToFraction(1);
        QVERIFY(timeline->tileRect(0).y() < 0);
        QVERIFY2(note->y() < 0, "it scrolls with the photos");
        QCOMPARE(timeline->tileRect(0).y() - note->y(), gap);
    }

    void aScreenReaderHearsWhatTheArrowKeysGoTo()
    {
        openShell();
        constexpr quint32 favorite = 1;
        constexpr quint32 video = 1 << 1;
        const qint64 taken = 1'714'572'300;
        rust::Vec<elea::bridge::AssetRow> all;
        all.push_back({7, taken, taken, 1.5F, 0x808080, favorite, 0, 0, 0});
        all.push_back({8, taken - 60, taken - 60, 1.5F, 0x808080, video, 62'000, 0, 0});
        auto *assets = page()->findChild<Assets *>();
        assets->setRows(all);
        const QString day = assets->longDateText(0);
        auto *timeline = page()->findChild<TimelineItem *>();
        timeline->forceActiveFocus();
        const auto name = [timeline] {
            QAccessibleInterface *list = QAccessible::queryAccessibleInterface(timeline);
            return list->role() == QAccessible::List ? list->text(QAccessible::Name) : QString();
        };
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QCOMPARE(timeline->selectedIndex(), 0);
        QCOMPARE(name(), u"Photos"_s);

        const ScreenReader reader;
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        const QString clip = u"Video, 1:02, %1, 14:04, 2 of 2"_s.arg(day);
        QCOMPARE(ScreenReader::takeHeard(), QStringList{clip});
        QCOMPARE(name(), clip);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        timeline->scrollToFraction(0.5);
        QCOMPARE(ScreenReader::takeHeard(), QStringList());

        page()->findChild<Selection *>()->toggle(0);
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QCOMPARE(ScreenReader::takeHeard(),
                 QStringList{u"Photo, %1, 14:05, Favorite, Selected, 1 of 2"_s.arg(day)});
        page()->findChild<Selection *>()->clear();
        QCOMPARE(ScreenReader::takeHeard(), QStringList());
        QCOMPARE(name(), u"Photo, %1, 14:05, Favorite, 1 of 2"_s.arg(day));

        // What it stood on is gone.
        assets->setRows({});
        QCOMPARE(name(), u"Photos"_s);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QCOMPARE(ScreenReader::takeHeard(), QStringList());
    }

    void theHeadingsStayWhileItScrolls()
    {
        openShell();
        auto *assets = page()->findChild<Assets *>();
        auto *timeline = page()->findChild<TimelineItem *>();
        // Fewer in the first month than fill the page, so two headings are in view.
        const auto months = [](qint64 latest) {
            rust::Vec<elea::bridge::AssetRow> rows;
            for (int i = 0; i < 200; ++i) {
                const qint64 taken = latest - (i < 5 ? i : i + 86'400 * 31);
                rows.push_back({100 + i, taken, taken, 1.5F, 0x808080, 0, 0, 0, 0});
            }
            return rows;
        };
        const auto headings = [this] {
            QList<QQuickItem *> all = visibleItems(page());
            all.removeIf([](const QQuickItem *item) { return item->objectName() != u"monthHeading"_s; });
            return all;
        };
        const auto named = [&headings] {
            QStringList names;
            for (const QQuickItem *heading : headings()) {
                const auto labels = heading->childItems().constFirst()->childItems();
                names.append(labels.constFirst()->property("text").toString());
            }
            return names;
        };
        assets->setRows(months(1'716'200'000));
        QTRY_COMPARE(named(), QStringList({u"May 2024"_s, u"April 2024"_s}));
        QVERIFY(shows(assets->dayText(0)) && shows(assets->dayText(5)));
        const QList<QQuickItem *> before = headings();
        const qreal gap = before[1]->y() - timeline->tileRect(5).y();

        timeline->scrollToFraction(0.01);
        QVERIFY(timeline->tileRect(0).y() < timeline->topInset() + timeline->headerHeight());
        QCOMPARE(headings(), before);
        QCOMPARE(before[1]->y() - timeline->tileRect(5).y(), gap);

        // The one that is left names the month that is.
        timeline->scrollToIndex(5, timeline->headerHeight());
        QTRY_COMPARE(named(), QStringList{u"April 2024"_s});

        // As many others in the same places.
        timeline->scrollToFraction(0);
        QTRY_VERIFY(shows(assets->dayText(0)));
        const QString day = assets->dayText(0);
        assets->setRows(months(1'721'500'000));
        QTRY_COMPARE(named(), QStringList({u"July 2024"_s, u"June 2024"_s}));
        QTRY_VERIFY(shows(assets->dayText(0)) && !shows(day));
    }

    void theDialogSaysWhatIsChosen()
    {
        load("import Elea\nContentsDialog {}");
        QVERIFY(QMetaObject::invokeMethod(m_root.get(), "ask", 7.0, QVariant(QVariantList{1})));
        QTRY_VERIFY(m_root->property("opened").toBool());
        const auto is = [this](const QString &name) { return button(name)->property("checked").toBool(); };
        QVERIFY(is(u"Receipt"_s) && !is(u"Document"_s) && !is(u"Handwriting"_s) && !is(u"Illustration"_s));
        QVERIFY2(!button(u"Save"_s)->isEnabled(), "nothing is another");
        press(u"Receipt"_s);
        press(u"Document"_s);
        QVERIFY(button(u"Save"_s)->isEnabled());
        QCOMPARE(m_root->property("shown").value<QList<int>>(), QList<int>{0});
        press(u"Receipt"_s);
        press(u"Document"_s);
        QVERIFY(!button(u"Save"_s)->isEnabled());
        press(u"Handwriting"_s);
        press(u"Save"_s);
        QTRY_VERIFY(!m_root->property("visible").toBool());

        QVERIFY(QMetaObject::invokeMethod(m_root.get(), "ask", 8.0, QVariant(QVariantList{})));
        QTRY_VERIFY(m_root->property("opened").toBool());
        QVERIFY2(!is(u"Receipt"_s) && !is(u"Handwriting"_s), "another photo begins anew");
    }

    void whatWasSaidCanBeTakenBack()
    {
        openShell();
        QVERIFY(QMetaObject::invokeMethod(page(), "recognised", Q_ARG(QString, u"1 photo taken out."_s), Q_ARG(QString, u"[]"_s)));
        const auto *message = item(u"message"_s);
        QTRY_VERIFY(message->isVisible());
        QCOMPARE(message->property("text").toString(), u"1 photo taken out."_s);
        QCOMPARE(message->property("action").toString(), u"Undo"_s);
    }

private:
    static rust::Vec<elea::bridge::AssetRow> rows()
    {
        rust::Vec<elea::bridge::AssetRow> rows;
        rows.push_back({7, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, 0, 0, 0, 0});
        return rows;
    }

    void load(const QByteArray &qml)
    {
        QQmlComponent component(m_engine.get());
        component.setData(qml, {});
        m_root.reset(component.create());
        QVERIFY2(m_root, qPrintable(component.errorString()));
        if (auto *item = qobject_cast<QQuickItem *>(m_root.get()))
            item->setParentItem(m_window->contentItem());
        else
            m_root->setProperty("parent", QVariant::fromValue(m_window->contentItem()));
    }

    void openShell()
    {
        load("import Elea\nShell { width: 1200; height: 800 }");
        page()->findChild<Assets *>()->setRows(rows());
    }

    void setCollection(const QString &id) const
    {
        page()->setProperty("scope", QVariant::fromValue(Assets::Scope::Collection));
        page()->setProperty("scopeId", id);
    }

    QQuickItem *page() const
    {
        return m_root->property("page").value<QQuickItem *>();
    }

    QQuickItem *item(const QString &name) const
    {
        auto *found = m_root->findChild<QQuickItem *>(name);
        if (!found)
            qFatal("No %s", qPrintable(name));
        return found;
    }

    bool shows(const QString &text) const
    {
        return std::ranges::any_of(visibleItems(m_window->contentItem()),
                                   [&](const QQuickItem *item) { return item->property("text").toString() == text; });
    }

    QQuickItem *button(const QString &name) const
    {
        for (QQuickItem *item : visibleItems(m_window->contentItem())) {
            if (item->property("down").isValid() && item->property("text").toString() == name)
                return item;
        }
        qFatal("No button %s", qPrintable(name));
    }

    void press(const QString &name) const
    {
        // The buttons of a dialog lie on each other until its first frame.
        static_cast<void>(m_window->grabWindow());
        QQuickItem *item = button(name);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, item->mapToScene({item->width() / 2, item->height() / 2}).toPoint());
    }

    const QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QObject> m_root;
};

QTEST_MAIN(TestContentActions)
#include "tst_contentactions.moc"
