#include "photolibrary.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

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
};

QTEST_MAIN(TestShell)
#include "tst_shell.moc"
