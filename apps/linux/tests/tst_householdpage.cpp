#include "household.h"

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

// The page of the shared library and its dialogs on a household the test sets.
class TestHouseholdPage : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        // The library the views reach as a singleton; nobody is signed in to it.
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1000, 1400);
        QQmlComponent component(m_engine.get());
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                property alias household: state
                property alias picker: picker
                property alias rule: rule
                property alias button: button
                width: 1000
                height: 1400
                Household { id: state }
                HouseholdPage { anchors.fill: parent; household: state; backTitle: "Photos" }
                DayPicker { id: picker; visible: false }
                RuleDialog { id: rule; household: state }
                AccountButton { id: button; household: state }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_household = m_root->property("household").value<Household *>();
        QVERIFY(m_household);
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

    void offersToCreateALibraryUnlessInvited()
    {
        QVERIFY(shows(u"You are not in a shared library"_s));
        QVERIFY(shows(u"Create shared library"_s));
        QVERIFY(!shows(u"Members"_s));

        elea::bridge::Household household{};
        household.received.push_back({rust::String("i1"), rust::String("Anna"), rust::String("Ben"), 1'766'000'000});
        m_household->setHousehold(household);
        QTRY_VERIFY(shows(u"Ben invited you into the shared library."_s));
        QVERIFY(shows(u"Join"_s));
        QVERIFY(shows(u"Decline"_s));
        // The server has a library already, so there is none to create.
        QVERIFY(!shows(u"Create shared library"_s));
    }

    void showsMembersAndWhoIsInvited()
    {
        auto household = family();
        household.sent.push_back({rust::String("i1"), rust::String("Cleo"), rust::String("Ben"), 1'766'000'000});
        m_household->setHousehold(household);
        QTRY_VERIFY(shows(u"Family"_s));
        QVERIFY(shows(u"Anna"_s) && shows(u"Ben"_s) && shows(u"Cleo"_s) && shows(u"You"_s));
        QVERIFY(std::ranges::any_of(texts(m_window->contentItem()), [](const QString &text) {
            return text.startsWith(u"Invited by Ben on "_s);
        }));
        QVERIFY(shows(u"Leave the shared library…"_s));
        QVERIFY(!shows(u"You are not in a shared library"_s));

        // The last member takes everything with them.
        household.members.clear();
        household.members.push_back({rust::String("Anna"), true});
        m_household->setHousehold(household);
        QTRY_VERIFY(shows(u"Dissolve the shared library…"_s));
    }

    void tellsMissingRulesFromUnknownOnes()
    {
        auto household = family();
        household.rules_known = false;
        m_household->setHousehold(household);
        QTRY_VERIFY(shows(u"Your rules show once the server can be reached."_s));
        QVERIFY(!item(u"Add rule…"_s)->isEnabled());

        m_household->setHousehold(family());
        QTRY_VERIFY(shows(u"No rules: nothing is shared automatically."_s));
        QVERIFY(item(u"Add rule…"_s)->isEnabled());

        household = family();
        household.rules.push_back({true, std::int32_t(QDate(2026, 3, 1).toJulianDay()), true});
        household.rules.push_back({false, 0, false});
        m_household->setHousehold(household);
        QTRY_VERIFY(shows(u"Only camera photos"_s));
        QVERIFY(shows(u"All photos and videos"_s));
        QVERIFY(shows(u"Whenever they were taken"_s));
        const QString day = QLocale().toString(QDate(2026, 3, 1), QLocale::LongFormat);
        QVERIFY2(shows(u"Taken from %1 on"_s.arg(day)), qPrintable(texts(m_window->contentItem()).join(u'|')));
        QVERIFY(item(u"Add rule…"_s)->isEnabled());

        while (household.rules.size() < size_t(Household::maxRules))
            household.rules.push_back({false, 0, false});
        m_household->setHousehold(household);
        QTRY_VERIFY(shows(u"No more rules can be added."_s));
        QVERIFY(!item(u"Add rule…"_s)->isEnabled());
    }

    void waitsWhileAChangeIsOnItsWay()
    {
        m_household->setLibrary(m_library.get());
        QSignalSpy failed(m_household, &Household::failed);
        QQuickItem *create = item(u"Create shared library"_s);
        // Whether the button answers each time a change begins or ends; it may be over before keyClick() returns.
        QList<bool> enabled;
        connect(m_household, &Household::busyChanged, create, [&enabled, create] { enabled.append(create->isEnabled()); });
        click(create);
        // An empty name is none.
        QTRY_VERIFY(m_window->activeFocusItem() && m_window->activeFocusItem()->inherits("QQuickTextField"));
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QVERIFY(enabled.isEmpty());
        for (const char key : {'H', 'o', 'm', 'e'})
            QTest::keyClick(m_window.get(), key);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_COMPARE(failed.size(), 1);
        QCOMPARE(enabled, (QList{false, true}));
    }

    void picksDays_data()
    {
        QTest::addColumn<QDate>("from");
        QTest::addColumn<int>("days");
        QTest::addColumn<QDate>("to");
        QTest::newRow("within a month") << QDate(2026, 3, 10) << 7 << QDate(2026, 3, 17);
        QTest::newRow("into the next year") << QDate(2026, 12, 31) << 1 << QDate(2027, 1, 1);
        QTest::newRow("a leap day") << QDate(2024, 3, 1) << -1 << QDate(2024, 2, 29);
        QTest::newRow("before the first year") << QDate(1, 1, 3) << -7 << QDate(1, 1, 3);
        QTest::newRow("after the last year") << QDate(9999, 12, 30) << 7 << QDate(9999, 12, 30);
        QTest::newRow("a year of two digits") << QDate(80, 1, 1) << 1 << QDate(80, 1, 2);
    }

    void picksDays()
    {
        QFETCH(QDate, from);
        QFETCH(int, days);
        QObject *picker = m_root->property("picker").value<QObject *>();
        choose(picker, from);
        QMetaObject::invokeMethod(picker, "shift", Q_ARG(int, days));
        QTEST(chosen(picker), "to");
    }

    void keepsTheDayWithinTheMonth()
    {
        QObject *picker = m_root->property("picker").value<QObject *>();
        QMetaObject::invokeMethod(picker, "choose", Q_ARG(int, 2026), Q_ARG(int, 1), Q_ARG(int, 31));
        QCOMPARE(chosen(picker), QDate(2026, 2, 28));
    }

    void takesATypedYearWhileItIsTyped()
    {
        auto *picker = m_root->property("picker").value<QQuickItem *>();
        choose(picker, QDate(2024, 2, 29));
        picker->setVisible(true);
        QQuickItem *field = nullptr;
        for (QQuickItem *item : picker->findChildren<QQuickItem *>()) {
            if (item->inherits("QQuickTextInput") && item->property("text") == u"2024"_s)
                field = item;
        }
        QVERIFY(field);
        field->forceActiveFocus();
        QVERIFY(QMetaObject::invokeMethod(field, "selectAll"));
        for (const char key : {'2', '0', '2'}) {
            QTest::keyClick(m_window.get(), key);
            QCOMPARE(chosen(picker), QDate(2024, 2, 29));
        }
        QTest::keyClick(m_window.get(), '8');
        QCOMPARE(chosen(picker), QDate(2028, 2, 29));
    }

    void editsARule()
    {
        QObject *dialog = m_root->property("rule").value<QObject *>();
        auto household = family();
        household.rules.push_back({true, std::int32_t(QDate(2026, 3, 1).toJulianDay()), true});
        m_household->setHousehold(household);

        edit(dialog, 0, m_household->rules().first());
        QCOMPARE(dialog->property("title").toString(), u"Edit rule"_s);
        QCOMPARE(dialog->property("start").toString(), u"2026-03-01"_s);
        QVERIFY(dialog->findChild<QObject *>(u"camera"_s)->property("checked").toBool());

        // The rules changed elsewhere, so this may be another one by now.
        household.rules.clear();
        m_household->setHousehold(household);
        QTRY_VERIFY(!dialog->property("visible").toBool());

        edit(dialog, 0, QVariant::fromValue(nullptr));
        QCOMPARE(dialog->property("title").toString(), u"Add rule"_s);
        QCOMPARE(dialog->property("start").toString(), QString());
        QVERIFY(!dialog->findChild<QObject *>(u"camera"_s)->property("checked").toBool());
        QCOMPARE(chosen(dialog->findChild<QObject *>(u"day"_s)), QDate::currentDate());
    }

    void theAccountButtonTellsOfAnInvitation()
    {
        QQuickItem *button = m_root->property("button").value<QQuickItem *>();
        const auto *badge = button->findChild<QQuickItem *>(u"invitationBadge"_s);
        QVERIFY(badge);
        QVERIFY(!badge->isVisible());
        elea::bridge::Household household{};
        household.received.push_back({rust::String("i1"), rust::String("Anna"), rust::String("Ben"), 1'766'000'000});
        m_household->setHousehold(household);
        QVERIFY(badge->isVisible());
        m_household->setHousehold(family());
        QVERIFY(!badge->isVisible());
    }

private:
    static elea::bridge::Household family()
    {
        elea::bridge::Household household{};
        household.member = true;
        household.name = "Family";
        household.members.push_back({rust::String("Anna"), true});
        household.members.push_back({rust::String("Ben"), false});
        household.rules_known = true;
        return household;
    }

    static void choose(QObject *picker, QDate day)
    {
        QMetaObject::invokeMethod(picker, "choose", Q_ARG(int, day.year()), Q_ARG(int, day.month() - 1),
                                  Q_ARG(int, day.day()));
    }

    static QDate chosen(const QObject *picker)
    {
        return {picker->property("year").toInt(), picker->property("month").toInt() + 1, picker->property("day").toInt()};
    }

    static void edit(QObject *dialog, int index, const QVariant &rule)
    {
        QMetaObject::invokeMethod(dialog, "edit", Q_ARG(int, index), Q_ARG(QVariant, rule));
        QTRY_VERIFY(dialog->property("opened").toBool());
    }

    static QList<QQuickItem *> below(QQuickItem *root)
    {
        QList<QQuickItem *> found;
        for (QQuickItem *child : root->childItems())
            found << child << below(child);
        return found;
    }

    static QStringList texts(QQuickItem *root)
    {
        QStringList found;
        for (const QQuickItem *item : below(root)) {
            if (item->inherits("QQuickText") && item->isVisible())
                found.append(item->property("text").toString());
        }
        return found;
    }

    bool shows(const QString &text) const { return texts(m_window->contentItem()).contains(text); }

    // The button that says `text`.
    // The button that says `text`, or whose tip does; one that shows if there is any.
    QQuickItem *item(const QString &text) const
    {
        QQuickItem *hidden = nullptr;
        for (QQuickItem *item : below(m_window->contentItem())) {
            if (!item->inherits("QQuickAbstractButton")
                || (item->property("text").toString() != text && item->property("tip").toString() != text))
                continue;
            if (item->isVisible())
                return item;
            hidden = item;
        }
        if (!hidden)
            qFatal("No button says %s", qPrintable(text));
        return hidden;
    }

    void click(QQuickItem *item) const
    {
        QVERIFY(item->isVisible() && item->isEnabled());
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {},
                          item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint());
    }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    Household *m_household = nullptr;
};

QTEST_MAIN(TestHouseholdPage)
#include "tst_householdpage.moc"
