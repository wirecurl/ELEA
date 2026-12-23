#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

class TestConfirmDialog : public QObject
{
    Q_OBJECT

private slots:
    void wrapsLongTexts()
    {
        QQmlEngine engine;
        QQuickWindow window;
        window.resize(1400, 600);
        QQmlComponent component(&engine);
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                property alias dialog: dialog
                width: 1400
                height: 600
                ConfirmDialog { id: dialog; title: "Sign out?"; acceptText: "Sign Out" }
            })",
                          {});
        const std::unique_ptr<QQuickItem> root(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(root, qPrintable(component.errorString()));
        root->setParentItem(window.contentItem());
        auto *dialog = root->property("dialog").value<QObject *>();
        QVERIFY(dialog);
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));

        dialog->setProperty("text", u"Short."_s);
        QMetaObject::invokeMethod(dialog, "open");
        QTRY_VERIFY(dialog->property("opened").toBool());
        const qreal width = dialog->property("width").toReal();
        const qreal height = dialog->property("height").toReal();
        QVERIFY2(width > 380 && width < 480, qPrintable(QString::number(width)));

        dialog->setProperty("text", u"The photos stay on the server. "_s.repeated(8));
        QTRY_VERIFY(dialog->property("height").toReal() > height + 40);
        QCOMPARE(dialog->property("width").toReal(), width);
    }
};

QTEST_MAIN(TestConfirmDialog)
#include "tst_confirmdialog.moc"
