#include "assets.h"
#include "photolibrary.h"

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

class TestShell : public QObject
{
    Q_OBJECT

private slots:
    void theExportNoticeStaysAboveTheDock()
    {
        // The library the views reach as a singleton; nobody is signed in to it.
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        window.resize(1200, 800);
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));

        const auto *notice = shell->findChild<QQuickItem *>(u"exportNotice"_s);
        QVERIFY(notice);
        const qreal bottom = notice->mapToItem(shell.get(), QPointF(0, notice->height())).y();
        for (const QString &name : {u"dock"_s, u"actionBar"_s}) {
            const auto *bar = shell->findChild<QQuickItem *>(name);
            QVERIFY2(bar, qPrintable(name));
            QCOMPARE_LT(bottom, bar->mapToItem(shell.get(), QPointF()).y());
        }
    }

    void theOpenPhotoSaysWhenItWasTakenOnceThatChanges()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());

        auto *page = shell->property("page").value<QQuickItem *>();
        auto *viewer = shell->findChild<QQuickItem *>(u"viewer"_s);
        QVERIFY(page && viewer);
        auto *assets = page->findChild<Assets *>();
        QVERIFY(assets);
        const auto takenAt = [assets](qint64 local) {
            rust::Vec<elea::bridge::AssetRow> rows;
            rows.push_back({1, local, 1.5F, 0x808080, 0, 0, 0, 0});
            assets->setRows(rows);
        };
        const auto shown = [page](const QString &text) {
            const auto labels = page->findChildren<QQuickItem *>();
            return std::ranges::count_if(labels, [&text](const QQuickItem *item) { return item->property("text") == text; });
        };
        takenAt(1'714'572'300);
        QVERIFY(QMetaObject::invokeMethod(viewer, "show", QVariant(0)));
        page->setProperty("infoShown", true);
        const QString before = assets->longDateText(0);
        QTRY_COMPARE(shown(before), 2);

        takenAt(1'683'036'300);
        QVERIFY(assets->longDateText(0) != before);
        QCOMPARE(shown(before), 0);
        QCOMPARE(shown(assets->longDateText(0)), 2);
    }

    void theInfoOfAPhotoOpensItsHistoryInTheEditor()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        QQmlComponent component(&engine);
        component.setData("import Elea\nShell { width: 1200; height: 800 }", {});
        const std::unique_ptr<QQuickItem> shell(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(shell, qPrintable(component.errorString()));
        shell->setParentItem(window.contentItem());

        auto *page = shell->property("page").value<QQuickItem *>();
        auto *viewer = shell->findChild<QQuickItem *>(u"viewer"_s);
        QVERIFY(page && viewer);
        rust::Vec<elea::bridge::AssetRow> rows;
        rows.push_back({7, 1'714'572'300, 1.5F, 0x808080, 0, 0, 0, 0});
        page->findChild<Assets *>()->setRows(rows);
        QVERIFY(QMetaObject::invokeMethod(viewer, "show", QVariant(0)));
        auto *editor = page->findChild<QObject *>(u"photoEditor"_s);
        auto *button = page->findChild<QObject *>(u"editHistory"_s);
        QVERIFY(editor && button);
        QVERIFY(!editor->property("active").toBool());
        QVERIFY(QMetaObject::invokeMethod(button, "click"));
        QVERIFY(editor->property("active").toBool());
        auto *view = editor->property("item").value<QObject *>();
        QVERIFY(view && view->property("historyShown").toBool());
        QCOMPARE(view->property("editor").value<QObject *>()->property("key").toLongLong(), 7);
    }
};

QTEST_MAIN(TestShell)
#include "tst_shell.moc"
