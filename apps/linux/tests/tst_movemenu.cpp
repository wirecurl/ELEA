#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

class TestMoveMenu : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(600, 400);
        QQmlComponent component(&m_engine);
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                property alias menu: move
                property int asked: 0
                width: 600
                height: 400
                MoveMenu {
                    id: move
                    x: 100
                    y: 100
                    keys: () => { asked += 1; return [1, 2] }
                }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_menu = m_root->property("menu").value<QObject *>();
        QVERIFY(m_menu);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
    }

    void asksWhereThePhotosAreEachTimeItOpens()
    {
        QCOMPARE(m_root->property("asked").toInt(), 0);
        open({});
        QCOMPARE(m_root->property("asked").toInt(), 1);
        QMetaObject::invokeMethod(m_menu, "close");
        QTRY_VERIFY(!m_menu->property("visible").toBool());
        open({});
        QCOMPARE(m_root->property("asked").toInt(), 2);
    }

    void offersTheLibraryThePhotosAreNotIn_data()
    {
        QTest::addColumn<bool>("personal");
        QTest::addColumn<bool>("shared");
        QTest::addColumn<bool>("others");
        QTest::addColumn<bool>("toShared");
        QTest::addColumn<bool>("toPersonal");
        QTest::newRow("nowhere") << false << false << false << false << false;
        QTest::newRow("personal") << true << false << false << true << false;
        QTest::newRow("shared by the user") << false << true << false << false << true;
        QTest::newRow("shared by someone else") << false << true << true << false << false;
        QTest::newRow("both") << true << true << false << true << true;
        QTest::newRow("both, some by someone else") << true << true << true << true << false;
    }

    void offersTheLibraryThePhotosAreNotIn()
    {
        QFETCH(bool, personal);
        QFETCH(bool, shared);
        QFETCH(bool, others);
        open({{u"personal"_s, personal}, {u"shared"_s, shared}, {u"others"_s, others}});
        QTEST(row(u"Shared Library"_s)->isEnabled(), "toShared");
        QTEST(row(u"Personal Library"_s)->isEnabled(), "toPersonal");
        QCOMPARE(row(u"Only the person who added a photo to the shared library can move it back."_s)->isVisible(), others);
    }

    void tellsWhichLibraryWasChosen()
    {
        QSignalSpy chosen(m_menu, SIGNAL(chosen(bool)));
        open({{u"personal"_s, true}, {u"shared"_s, true}, {u"others"_s, false}});
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(chosen.size(), 1);
        QCOMPARE(chosen.takeFirst().first().toBool(), true);
        QTRY_VERIFY(!m_menu->property("visible").toBool());

        open({{u"personal"_s, false}, {u"shared"_s, true}, {u"others"_s, false}});
        click(row(u"Personal Library"_s));
        QCOMPARE(chosen.size(), 1);
        QCOMPARE(chosen.first().first().toBool(), false);
    }

private:
    // `where` stands in for what the library of an account answers.
    void open(const QVariantMap &where) const
    {
        QMetaObject::invokeMethod(m_menu, "open");
        QTRY_VERIFY(m_menu->property("opened").toBool());
        m_menu->setProperty("where", where);
    }

    QQuickItem *row(const QString &text) const
    {
        const int count = m_menu->property("count").toInt();
        for (int index = 0; index < count; ++index) {
            QQuickItem *item = nullptr;
            QMetaObject::invokeMethod(m_menu, "itemAt", Q_RETURN_ARG(QQuickItem *, item), Q_ARG(int, index));
            if (item && item->property("text").toString() == text)
                return item;
        }
        qFatal("No row says %s", qPrintable(text));
    }

    void click(QQuickItem *item) const
    {
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {},
                          item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint());
    }

    QQmlEngine m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QObject *m_menu = nullptr;
};

QTEST_MAIN(TestMoveMenu)
#include "tst_movemenu.moc"
