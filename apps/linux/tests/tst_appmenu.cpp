#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

class TestAppMenu : public QObject
{
    Q_OBJECT

private slots:
    void goesPastHiddenRowsWithTheKeys()
    {
        QQmlEngine engine;
        QQuickWindow window;
        window.resize(600, 400);
        QQmlComponent component(&engine);
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                property alias menu: menu
                property list<string> chosen
                width: 600
                height: 400
                AppMenu {
                    id: menu
                    property bool all: false
                    AppMenuItem { visible: menu.all; text: "first"; onTriggered: chosen.push(text) }
                    AppMenuItem { text: "second"; onTriggered: chosen.push(text) }
                    AppMenuItem { visible: menu.all; text: "third"; onTriggered: chosen.push(text) }
                    AppMenuItem { text: "fourth"; onTriggered: chosen.push(text) }
                }
            })",
                          {});
        const std::unique_ptr<QQuickItem> root(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(root, qPrintable(component.errorString()));
        root->setParentItem(window.contentItem());
        auto *menu = root->property("menu").value<QObject *>();
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));

        const auto choose = [&](int downs) {
            QMetaObject::invokeMethod(menu, "open");
            QTRY_VERIFY(menu->property("opened").toBool());
            for (int press = 0; press < downs; ++press)
                QTest::keyClick(&window, Qt::Key_Down);
            QTest::keyClick(&window, Qt::Key_Return);
            QTRY_VERIFY(!menu->property("visible").toBool());
        };
        choose(1);
        choose(2);
        QCOMPARE(root->property("chosen").toStringList(), QStringList({u"second"_s, u"fourth"_s}));

        menu->setProperty("all", true);
        choose(1);
        choose(3);
        QCOMPARE(root->property("chosen").toStringList().sliced(2), QStringList({u"first"_s, u"third"_s}));
    }

    void ticksWhatIsChosenAndNotWhatIsClicked()
    {
        QQmlEngine engine;
        QQuickWindow window;
        window.resize(600, 400);
        QQmlComponent component(&engine);
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                id: root
                property alias menu: menu
                property string chosen: "one"
                // As a server does that has yet to answer.
                property bool refuses: false
                property int clicks: 0
                readonly property list<string> ticked: [one, two].filter(row => row.trailing !== "").map(row => row.text)
                width: 600
                height: 400
                function choose(text: string) {
                    ++clicks
                    if (!refuses)
                        chosen = text
                }
                AppMenu {
                    id: menu
                    AppMenuItem { id: one; text: "one"; tickable: true; ticked: root.chosen === text; onTriggered: root.choose(text) }
                    AppMenuItem { id: two; text: "two"; tickable: true; ticked: root.chosen === text; onTriggered: root.choose(text) }
                }
            })",
                          {});
        const std::unique_ptr<QQuickItem> root(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(root, qPrintable(component.errorString()));
        root->setParentItem(window.contentItem());
        auto *menu = root->property("menu").value<QObject *>();
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));

        const auto tickedAfter = [&](int downs) {
            QMetaObject::invokeMethod(menu, "open");
            [&] { QTRY_VERIFY(menu->property("opened").toBool()); }();
            for (int press = 0; press < downs; ++press)
                QTest::keyClick(&window, Qt::Key_Down);
            QTest::keyClick(&window, Qt::Key_Return);
            [&] { QTRY_VERIFY(!menu->property("visible").toBool()); }();
            return root->property("ticked").toStringList();
        };
        QCOMPARE(tickedAfter(1), QStringList{u"one"_s});
        QCOMPARE(tickedAfter(2), QStringList{u"two"_s});
        QCOMPARE(tickedAfter(2), QStringList{u"two"_s});
        root->setProperty("refuses", true);
        QCOMPARE(tickedAfter(1), QStringList{u"two"_s});
        QCOMPARE(root->property("clicks").toInt(), 4);
    }
};

QTEST_MAIN(TestAppMenu)
#include "tst_appmenu.moc"
