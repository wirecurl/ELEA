#include "corrections.h"
#include "placesearch.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

elea::bridge::CaptureTimes capturedAt(qint64 local, std::initializer_list<qint64> keys)
{
    elea::bridge::CaptureTimes times{};
    times.error = elea::bridge::ErrorKind::None;
    for (const qint64 key : keys)
        times.dated.push_back(key);
    times.first = {local, 0, true, 7200};
    times.last = times.first;
    times.has_offset = true;
    times.offset = 7200;
    return times;
}

elea::bridge::Corrected corrected(std::uint32_t count, elea::bridge::ErrorKind error = elea::bridge::ErrorKind::None)
{
    elea::bridge::Corrected answer{};
    answer.error = error;
    answer.count = count;
    if (count > 0) {
        answer.commands.push_back("c1");
        answer.commands.push_back("c2");
    }
    return answer;
}

elea::bridge::FoundPlace place(const char *city, const char *region, const char *country)
{
    return {city, region, country, 47.5584, 7.5733};
}

} // namespace

// The corrections and the dialogs that ask for them. Nobody is signed in, so the test stands in for the server.
class TestCorrections : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase() { QLocale::setDefault(QLocale(QLocale::English, QLocale::UnitedStates)); }

    void init()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1000, 900);
        QQmlComponent component(m_engine.get());
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                property int finished: 0
                property alias actions: actions
                width: 1000
                height: 900
                function askTime(keys) { actions.askTime(keys, () => ++finished) }
                function askLocation(keys) { actions.askLocation(keys, () => ++finished) }
                CorrectionActions { id: actions }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
        m_actions = m_root->property("actions").value<QObject *>();
        m_corrections = m_actions->findChild<Corrections *>();
        QVERIFY(m_corrections);
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void tellsWhatWasDoneAndHowToTakeItBack()
    {
        QSignalSpy told(m_actions, SIGNAL(corrected(QString, QString, QString)));
        askTime({1, 2});
        m_corrections->setResult(Corrections::Change::Time, corrected(2));
        QCOMPARE(told.count(), 1);
        QCOMPARE(told[0], QVariantList({u"Changed the time of 2 item(s)."_s, QString(), u"c1,c2"_s}));
        QCOMPARE(m_root->property("finished"), 1);
        QTRY_VERIFY(!dialog("timeDialog")->property("visible").toBool());

        // The rest failed.
        m_corrections->setResult(Corrections::Change::NoLocation, corrected(500, elea::bridge::ErrorKind::Offline));
        QCOMPARE(told[1][0], u"Removed the location of 500 item(s)."_s);
        QCOMPARE(told[1][1], PhotoLibrary::describeLive(PhotoLibrary::Problem::Offline));
        QCOMPARE(told[1][2], u"c1,c2"_s);
    }

    void whatWasLeftOutIsToldAfterWhatWasDone()
    {
        QStringList order;
        connect(m_corrections, &Corrections::done, this, [&order] { order.append(u"done"_s); });
        QSignalSpy leftOut(m_library.get(), &PhotoLibrary::photosLeftOut);
        connect(m_library.get(), &PhotoLibrary::photosLeftOut, this, [&order] { order.append(u"left out"_s); });
        askTime({1, 2, 3});
        elea::bridge::Corrected answer = corrected(2);
        m_corrections->setResult(Corrections::Change::Time, answer);
        QVERIFY(leftOut.isEmpty());
        order.clear();
        answer.left_out = 1;
        m_corrections->setResult(Corrections::Change::Time, answer);
        QCOMPARE(order, QStringList({u"done"_s, u"left out"_s}));
        QCOMPARE(leftOut[0], QVariantList({1}));
    }

    void aRefusalStaysInTheDialog()
    {
        QSignalSpy told(m_actions, SIGNAL(corrected(QString, QString, QString)));
        askTime({1});
        m_corrections->setResult(Corrections::Change::Time, corrected(0, elea::bridge::ErrorKind::Offline));
        QVERIFY(told.isEmpty());
        QCOMPARE(m_root->property("finished"), 0);
        QVERIFY(dialog("timeDialog")->property("visible").toBool());
        QTRY_VERIFY(texts().contains(PhotoLibrary::describeLive(PhotoLibrary::Problem::Offline)));
    }

    void waitsForOneAtATime()
    {
        QSignalSpy failed(m_corrections, &Corrections::failed);
        m_corrections->resetTime({1});
        QVERIFY(m_corrections->busy());
        m_corrections->removeLocation({1});
        QTRY_COMPARE(failed.count(), 1);
        QVERIFY(!m_corrections->busy());
        QTest::qWait(50);
        QCOMPARE(failed.count(), 1);
        m_corrections->undo(u"no command"_s);
        QTRY_COMPARE(failed.count(), 2);
        m_corrections->setLocation({1}, {});
        QVERIFY(!m_corrections->busy());
    }

    void shiftsByDaysHoursAndMinutes()
    {
        CaptureTimes *times = askTime({1, 2});
        QTRY_VERIFY(texts().contains(u"Shift"_s) && texts().contains(u"Direction"_s));
        QVERIFY(!button(u"Save"_s)->isEnabled());
        for (const auto &[name, value] : {std::pair("days", 2), std::pair("hours", 1), std::pair("minutes", 30)}) {
            auto *amount = dialog("timeDialog")->findChild<QObject *>(QLatin1StringView(name));
            QVERIFY(amount);
            amount->setProperty("value", value);
        }
        QVERIFY(QMetaObject::invokeMethod(dialog("timeDialog"), "shift"));
        QCOMPARE(times->shift(), ((2 * 24 + 1) * 60 + 30) * 60);
        QTRY_VERIFY(button(u"Save"_s)->isEnabled());

        // The next time it starts over.
        QCOMPARE(askTime({1, 2})->shift(), 0);
        QVERIFY(!button(u"Save"_s)->isEnabled());
    }

    void takesATypedShiftWhileItIsTyped()
    {
        CaptureTimes *times = askTime({1, 2});
        QTRY_VERIFY(dialog("timeDialog")->property("opened").toBool());
        for (const char *name : {"days", "hours", "minutes"}) {
            auto *amount = dialog("timeDialog")->findChild<QQuickItem *>(QLatin1StringView(name));
            QVERIFY(amount);
            const auto items = shown();
            const auto field = std::ranges::find_if(items, [amount](const QQuickItem *item) {
                return item->inherits("QQuickTextInput") && amount->isAncestorOf(item);
            });
            QVERIFY(field != items.end());
            (*field)->forceActiveFocus();
            QVERIFY(QMetaObject::invokeMethod(*field, "selectAll"));
            type(u"12"_s);
        }
        // Without a key or a click that ends it, as a button takes no focus from the mouse.
        QCOMPARE(times->shift(), ((12 * 24 + 12) * 60 + 12) * 60);
        QTRY_VERIFY(button(u"Save"_s)->isEnabled());
    }

    void takesATypedTime()
    {
        CaptureTimes *times = askTime({1});
        QTRY_VERIFY(dialog("timeDialog")->property("opened").toBool());
        QVERIFY2(!texts().contains(u"Shift"_s), "one has nothing to keep its distance to");
        auto *field = dialog("timeDialog")->findChild<QQuickItem *>(u"time"_s);
        QVERIFY(field);
        field->forceActiveFocus();
        QVERIFY(QMetaObject::invokeMethod(field, "selectAll"));
        type(u"9:3"_s);
        QVERIFY(!times->timeValid());
        QVERIFY(std::ranges::any_of(texts(), [](const QString &text) { return text.startsWith(u"Enter a time such as"_s); }));
        type(u"0"_s);
        QVERIFY(times->timeValid());
        QTRY_VERIFY(button(u"Save"_s)->isEnabled());
        QCOMPARE(times->correction()->moment.local % 86'400, (9 * 60 + 30) * 60);
    }

    void findsAPlaceByItsName()
    {
        QVERIFY(QMetaObject::invokeMethod(m_root.get(), "askLocation", QVariant(QVariantList{1, 2})));
        QTRY_VERIFY(dialog("locationDialog")->property("opened").toBool());
        auto *search = dialog("locationDialog")->findChild<PlaceSearch *>();
        QVERIFY(search);
        QVERIFY(!button(u"Save"_s)->isEnabled());
        type(u"Bas"_s);
        QCOMPARE(search->text(), u"Bas"_s);
        QCOMPARE(search->status(), PlaceSearch::Status::Searching);
        QTRY_COMPARE(search->status(), PlaceSearch::Status::Failed);

        elea::bridge::PlacesResult result{};
        result.error = elea::bridge::ErrorKind::None;
        result.places.push_back(place("Basel", "Basel-City", "CH"));
        result.places.push_back(place("Berlin", "Berlin", "DE"));
        search->setResult(result);
        QCOMPARE(search->places()[1].toMap()[u"label"_s], u"Berlin, Germany"_s);
        QTRY_VERIFY(texts().contains(u"Basel, Basel-City, Switzerland"_s));

        // Escape ends the search before the dialog.
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QCOMPARE(search->text(), QString());
        QVERIFY(dialog("locationDialog")->property("opened").toBool());
        type(u"Bas"_s);
        search->setResult(result);

        // Enter takes the place and only then saves.
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QVERIFY(dialog("locationDialog")->property("opened").toBool());
        QVERIFY(!m_corrections->busy());
        QCOMPARE(search->text(), QString());
        QTRY_VERIFY(button(u"Save"_s)->isEnabled());
        QTRY_VERIFY(std::ranges::any_of(texts(), [](const QString &text) { return text.contains(u"Basel, Basel-City, Switzerland · 47.5584° N"_s); }));
        // The library may answer before the key is up again.
        QSignalSpy busy(m_corrections, &Corrections::busyChanged);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_COMPARE(busy.count(), 2);
    }

    void forgetsPlacesOfANameThatIsGone()
    {
        PlaceSearch search;
        search.setProperty("library", QVariant::fromValue(m_library.get()));
        search.setText(u"Basel"_s);
        elea::bridge::PlacesResult result{};
        result.places.push_back(place("Basel", "", "CH"));
        search.setResult(result);
        QCOMPARE(search.places().size(), 1);
        search.setText(u"  "_s);
        QCOMPARE(search.places().size(), 0);
        QCOMPARE(search.status(), PlaceSearch::Status::None);
        // Nor does one still on its way arrive.
        search.setText(u"Bern"_s);
        QTest::qWait(210);
        search.setText({});
        QTest::qWait(100);
        QCOMPARE(search.status(), PlaceSearch::Status::None);
    }

private:
    QObject *dialog(const char *name) { return m_actions->findChild<QObject *>(QLatin1StringView(name)); }

    // Opens the dialog and answers as the server would.
    CaptureTimes *askTime(const QVariantList &keys)
    {
        QMetaObject::invokeMethod(m_root.get(), "askTime", QVariant(keys));
        auto *times = dialog("timeDialog")->findChild<CaptureTimes *>();
        if (!times || !QTest::qWaitFor([times] { return times->status() == CaptureTimes::Status::Failed; })) {
            QTest::qFail("the times were not asked for", __FILE__, __LINE__);
            return times;
        }
        times->setResult(keys.size() > 1 ? capturedAt(1'714'572'300, {1, 2}) : capturedAt(1'714'572'300, {1}));
        return times;
    }

    void type(const QString &text)
    {
        for (const QChar key : text)
            QTest::keyClick(m_window.get(), key.toLatin1());
    }

    QList<QQuickItem *> shown() const
    {
        QList<QQuickItem *> items{m_window->contentItem()};
        for (qsizetype i = 0; i < items.size(); ++i) {
            for (QQuickItem *child : items[i]->childItems()) {
                if (child->isVisible())
                    items.append(child);
            }
        }
        return items;
    }

    QStringList texts() const
    {
        QStringList texts;
        for (const QQuickItem *item : shown()) {
            if (const QString text = item->property("text").toString(); !text.isEmpty())
                texts.append(text);
        }
        return texts;
    }

    QQuickItem *button(const QString &text) const
    {
        for (QQuickItem *item : shown()) {
            if (item->inherits("QQuickAbstractButton") && item->property("text") == text)
                return item;
        }
        return nullptr;
    }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QObject *m_actions = nullptr;
    Corrections *m_corrections = nullptr;
};

QTEST_MAIN(TestCorrections)
#include "tst_corrections.moc"
