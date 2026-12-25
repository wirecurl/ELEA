#include "assets.h"
#include "photolibrary.h"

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

class TestTrashDialog : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        m_directory = std::make_unique<QTemporaryDir>();
        QVERIFY(m_directory->isValid());
        // The library the views reach as a singleton. Nobody is signed in to it, so it refuses every change.
        m_library = std::make_unique<PhotoLibrary>(m_directory->filePath(u"data"_s), m_directory->filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1200, 800);
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void saysHowManyGoAndWhatThatMeans_data()
    {
        QTest::addColumn<QVariantList>("keys");
        QTest::addColumn<bool>("stacks");
        QTest::addColumn<bool>("shared");
        QTest::addColumn<QString>("count");
        const QVariantList one{7};
        const QVariantList three{7, 8, 9};
        QTest::newRow("a photo") << one << false << false << u"1"_s;
        QTest::newRow("a stack") << three << true << false << u"3"_s;
        QTest::newRow("shared photos") << three << false << true << u"3"_s;
        QTest::newRow("a shared stack") << three << true << true << u"3"_s;
    }

    void saysHowManyGoAndWhatThatMeans()
    {
        QFETCH(QVariantList, keys);
        QFETCH(bool, stacks);
        QFETCH(bool, shared);
        QFETCH(QString, count);
        load("import QtQuick\nimport Elea\nItem { property alias dialog: dialog; TrashDialog { id: dialog } }");
        auto *dialog = m_root->property("dialog").value<QObject *>();
        QVERIFY(dialog);
        dialog->setProperty("keys", keys);
        dialog->setProperty("stacks", stacks);
        dialog->setProperty("shared", shared);
        const QString title = dialog->property("title").toString();
        QVERIFY2(title.contains(count), qPrintable(title));
        const QString text = dialog->property("text").toString();
        QCOMPARE(text.contains(u"Stacks go to the trash with all their photos."), stacks);
        QCOMPARE(text.contains(u"disappear for every member"), shared);
        QVERIFY(text.contains(u"deleted for good"));
    }

    void nothingGoesBeforeTheAnswer()
    {
        load("import Elea\nShell { width: 1200; height: 800 }");
        auto *assets = m_root->findChild<Assets *>();
        auto *dialog = m_root->findChild<QObject *>(u"trashDialog"_s);
        QVERIFY(assets && dialog);
        // What an account brings.
        QVERIFY(assets->parent()->setProperty("keepsTrash", true));
        rust::Vec<elea::bridge::AssetRow> rows;
        for (const qint64 key : {1, 2, 3})
            rows.push_back({key, 1'797'681'600 - key * 60, 1'797'681'600 - key * 60, 1.5F, 0x808080, 0, 0, 0, 0});
        assets->setRows(rows);
        auto *selection = m_root->findChild<QObject *>(u"timeline"_s)->property("selection").value<QObject *>();
        QVERIFY(selection);
        QMetaObject::invokeMethod(selection, "selectAll");
        QCOMPARE(selection->property("count").toInt(), 3);

        const QSignalSpy refused(m_library.get(), &PhotoLibrary::changeFailed);
        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QTRY_VERIFY(dialog->property("opened").toBool());
        QCOMPARE(dialog->property("keys").toList().size(), 3);
        QCOMPARE(refused.size(), 0);

        QMetaObject::invokeMethod(dialog, "reject");
        QTRY_VERIFY(!dialog->property("visible").toBool());
        QCOMPARE(refused.size(), 0);
        QCOMPARE(selection->property("count").toInt(), 3);

        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        QTRY_VERIFY(dialog->property("opened").toBool());
        QMetaObject::invokeMethod(dialog, "accept");
        QCOMPARE(refused.size(), 1);
        QCOMPARE(selection->property("count").toInt(), 0);
    }

private:
    void load(const QByteArray &qml)
    {
        QQmlComponent component(m_engine.get());
        component.setData(qml, {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
        m_window->requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(m_window.get()));
    }

    std::unique_ptr<QTemporaryDir> m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
};

QTEST_MAIN(TestTrashDialog)
#include "tst_trashdialog.moc"
