#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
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

    void onlyShownButtonsTakeRoom_data()
    {
        QTest::addColumn<bool>("cancellable");
        QTest::addColumn<QString>("otherText");
        QTest::addColumn<QStringList>("buttons");
        const QString other = u"Leave in the library"_s;
        QTest::newRow("one") << false << QString() << QStringList{u"Done"_s};
        QTest::newRow("two") << true << QString() << QStringList{u"Cancel"_s, u"Done"_s};
        QTest::newRow("two without cancel") << false << other << QStringList{other, u"Done"_s};
        QTest::newRow("three") << true << other << QStringList{u"Cancel"_s, other, u"Done"_s};
    }

    void onlyShownButtonsTakeRoom()
    {
        QFETCH(const bool, cancellable);
        QFETCH(const QString, otherText);
        QFETCH(const QStringList, buttons);
        QQmlEngine engine;
        QQuickWindow window;
        window.resize(900, 600);
        QQmlComponent component(&engine);
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                property alias dialog: dialog
                width: 900
                height: 600
                AppDialog { id: dialog; title: "Links"; acceptText: "Done"; contentItem: Item { implicitWidth: 560; implicitHeight: 80 } }
            })",
                          {});
        const std::unique_ptr<QQuickItem> root(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(root, qPrintable(component.errorString()));
        root->setParentItem(window.contentItem());
        auto *dialog = root->property("dialog").value<QObject *>();
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));
        QMetaObject::invokeMethod(dialog, "open");
        QTRY_VERIFY(dialog->property("opened").toBool());
        // Also when they come and go while it is open.
        dialog->setProperty("otherText", otherText);
        dialog->setProperty("cancellable", cancellable);

        auto *footer = dialog->property("footer").value<QQuickItem *>();
        QTRY_COMPARE(texts(footer), buttons);
        // The row moves its buttons with the next frame.
        QTRY_COMPARE(gaps(footer), QList<qreal>(buttons.size() - 1, 8) << 24);
        QTRY_COMPARE(footer->implicitWidth(), footer->width() - shown(footer, footer).first()->mapToItem(footer, QPointF()).x() + 24);
    }

private:
    // The buttons in sight, from left to right.
    static QList<QQuickItem *> shown(const QQuickItem *item, const QQuickItem *footer)
    {
        QList<QQuickItem *> found;
        for (QQuickItem *child : item->childItems()) {
            if (child->isVisible() && child->inherits("QQuickAbstractButton"))
                found.append(child);
            else
                found.append(shown(child, footer));
        }
        std::ranges::sort(found, {}, [footer](const QQuickItem *button) { return button->mapToItem(footer, QPointF()).x(); });
        return found;
    }

    static QStringList texts(const QQuickItem *footer)
    {
        QStringList texts;
        for (const QQuickItem *button : shown(footer, footer))
            texts.append(button->property("text").toString());
        return texts;
    }

    // Behind each of them: to the next, and of the last to the edge.
    static QList<qreal> gaps(const QQuickItem *footer)
    {
        const auto buttons = shown(footer, footer);
        QList<qreal> gaps;
        for (qsizetype i = 0; i < buttons.size(); ++i) {
            const qreal next = i + 1 < buttons.size() ? buttons[i + 1]->mapToItem(footer, QPointF()).x() : footer->width();
            gaps.append(next - buttons[i]->mapToItem(footer, QPointF(buttons[i]->width(), 0)).x());
        }
        return gaps;
    }
};

QTEST_MAIN(TestConfirmDialog)
#include "tst_confirmdialog.moc"
