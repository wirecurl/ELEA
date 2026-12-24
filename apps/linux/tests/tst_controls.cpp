#include <QDirIterator>
#include <QFile>
#include <QGuiApplication>
#include <QClipboard>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QRegularExpression>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

// The look of the app for the controls of Qt Quick Controls, which keep how they behave.
class TestControls : public QObject
{
    Q_OBJECT

private slots:
    void noneHasTheLookOfQt()
    {
        // What draws each control, which one without a look of its own takes from the style of Qt.
        static const QHash<QString, QString> looks = [] {
            QHash<QString, QString> looks;
            for (const char *type : {"Button", "ComboBox", "Dialog", "Frame", "GroupBox", "ItemDelegate", "Menu", "MenuItem",
                                     "Pane", "Popup", "RangeSlider", "RoundButton", "Slider", "SpinBox", "TabButton",
                                     "TextArea", "TextField", "ToolBar", "ToolButton"})
                looks.insert(QLatin1StringView(type), u"background"_s);
            for (const char *type : {"CheckBox", "CheckDelegate", "RadioButton", "RadioDelegate", "Switch", "SwitchDelegate"})
                looks.insert(QLatin1StringView(type), u"indicator"_s);
            for (const char *type : {"BusyIndicator", "MenuSeparator", "ProgressBar"})
                looks.insert(QLatin1StringView(type), u"contentItem"_s);
            return looks;
        }();
        static const QRegularExpression control(
            QString::fromLatin1(R"(^( *)(?:component \w+: |[\w.]+: )?(\w+) \{(.*))"));

        int seen = 0;
        QDirIterator files(QStringLiteral(ELEA_QML_DIR), {u"*.qml"_s});
        while (files.hasNext()) {
            QFile file(files.next());
            QVERIFY(file.open(QIODevice::ReadOnly));
            const QStringList lines = QString::fromUtf8(file.readAll()).split(u'\n');
            for (qsizetype line = 0; line < lines.size(); ++line) {
                const QRegularExpressionMatch match = control.match(lines[line]);
                const QString look = looks.value(match.captured(2));
                if (look.isEmpty())
                    continue;
                ++seen;
                const QString indent = match.captured(1);
                const QString own = indent + u"    "_s + look + u':';
                bool found = false;
                if (match.captured(3).isEmpty()) {
                    for (qsizetype inner = line + 1; inner < lines.size() && lines[inner] != indent + u'}'; ++inner)
                        found = found || lines[inner].startsWith(own);
                }
                QVERIFY2(found, qPrintable(u"%1:%2: a %3 without a look of the app"_s
                                               .arg(file.fileName(), QString::number(line + 1), match.captured(2))));
            }
        }
        QVERIFY(seen > 20);
    }

    void aCardSaysAllOfItsNotesAtItsUsualSize()
    {
        QObject *card = load(uR"(
            Card {
                width: 224
                caption: "All my clips"
                detail: "1 Objekt  ·  Dezember 2026"
                mark: "zap"
                markText: "Intelligentes Album"
                notes: ["Kriterien prüfen", "Geteilt von Ben Moser"]
            })"_s.toUtf8());
        QList<QQuickItem *> items{qobject_cast<QQuickItem *>(card)};
        QStringList lines;
        for (qsizetype i = 0; i < items.size(); ++i) {
            items.append(items[i]->childItems());
            if (!items[i]->inherits("QQuickLabel"))
                continue;
            lines.append(items[i]->property("text").toString());
            QVERIFY2(!items[i]->property("truncated").toBool(), qPrintable(lines.last()));
        }
        lines.sort();
        QCOMPARE(lines, (QStringList{u"1 Objekt  ·  Dezember 2026"_s, u"All my clips"_s, u"Geteilt von Ben Moser"_s, u"Kriterien prüfen"_s}));
    }

    void aDialogEndsWithItsAction_data()
    {
        QTest::addColumn<bool>("waits");
        QTest::newRow("closes") << false;
        QTest::newRow("waits") << true;
    }

    void aDialogEndsWithItsAction()
    {
        QFETCH(const bool, waits);
        QObject *root = load(R"(
            Item {
                id: root
                property alias dialog: dialog
                property int accepted: 0
                property int applied: 0
                property int rejected: 0
                AppDialog {
                    id: dialog
                    title: "Rename"
                    acceptText: "Save"
                    contentWidth: 300
                    contentItem: Item {}
                    onAccepted: ++root.accepted
                    onApplied: ++root.applied
                    onRejected: ++root.rejected
                }
            })");
        auto *dialog = root->property("dialog").value<QObject *>();
        dialog->setProperty("waits", waits);
        const auto open = [&] {
            QMetaObject::invokeMethod(dialog, "open");
            QTRY_VERIFY(dialog->property("opened").toBool());
        };
        open();
        auto *footer = dialog->property("footer").value<QQuickItem *>();
        QQuickItem *cancel = button(footer, u"Cancel"_s);
        QQuickItem *save = button(footer, u"Save"_s);
        QVERIFY(cancel->mapToScene({cancel->width(), 0}).x() < save->mapToScene({0, 0}).x());
        QCOMPARE(save->mapToItem(footer, {save->width(), 0}).x(), footer->width() - 24);

        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QVERIFY(cancel->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QVERIFY(save->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(root->property("accepted").toInt(), waits ? 0 : 1);
        QCOMPARE(root->property("applied").toInt(), waits ? 1 : 0);
        QCOMPARE(dialog->property("opened").toBool(), waits);

        QTRY_VERIFY(waits || !dialog->property("visible").toBool());
        open();
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!dialog->property("visible").toBool());
        QCOMPARE(root->property("rejected").toInt(), 1);
        open();
        click(cancel);
        QTRY_VERIFY(!dialog->property("visible").toBool());
        QCOMPARE(root->property("rejected").toInt(), 2);
        QCOMPARE(root->property("accepted").toInt() + root->property("applied").toInt(), 1);
    }

    void everyDialogTakesTheButtonsOfAppDialog()
    {
        static const QRegularExpression own(uR"(^ *(?:[\w.]+: )?(?:Dialog|DialogButtonBox) \{)"_s,
                                            QRegularExpression::MultilineOption);
        QStringList with;
        QDirIterator files(QStringLiteral(ELEA_QML_DIR), {u"*.qml"_s});
        while (files.hasNext()) {
            QFile file(files.next());
            QVERIFY(file.open(QIODevice::ReadOnly));
            if (own.match(QString::fromUtf8(file.readAll())).hasMatch())
                with.append(files.fileName());
        }
        QCOMPARE(with, QStringList{u"AppDialog.qml"_s});
    }

    void aComboBoxIsUsedWithTheKeys()
    {
        QObject *box = load(R"(
            AppComboBox {
                width: 160
                textRole: "label"
                valueRole: "value"
                model: Array.from({ length: 60 }, (_, value) => ({ value, label: "Row " + value }))
            })");
        auto *popup = box->property("popup").value<QObject *>();
        focus(box);
        QCOMPARE(box->property("displayText").toString(), u"Row 0"_s);

        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QTRY_VERIFY(popup->property("opened").toBool());
        // More rows than fit scroll within the window.
        QVERIFY(popup->property("height").toReal() <= m_window->height() - 16);
        QVERIFY(popup->property("y").toReal() + item(box)->y() >= 0);
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_VERIFY(!popup->property("visible").toBool());
        QCOMPARE(box->property("currentValue").toInt(), 2);
        QCOMPARE(shownText(box), u"Row 2"_s);

        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QTRY_VERIFY(popup->property("opened").toBool());
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!popup->property("visible").toBool());
        QCOMPARE(box->property("currentValue").toInt(), 2);
    }

    void aSpinBoxTakesTypingKeysAndClicks()
    {
        QObject *box = load(R"(AppSpinBox { width: 120; from: 1; to: 30; value: 4 })");
        focus(box);
        QTest::keyClick(m_window.get(), Qt::Key_Up);
        QCOMPARE(box->property("value").toInt(), 5);

        const auto sign = [&](const char *side) {
            return qvariant_cast<QObject *>(box->property(side))->property("indicator").value<QQuickItem *>();
        };
        click(sign("up"));
        QCOMPARE(box->property("value").toInt(), 6);
        click(sign("down"));
        click(sign("down"));
        QCOMPARE(box->property("value").toInt(), 4);

        auto *input = box->property("contentItem").value<QQuickItem *>();
        input->forceActiveFocus();
        QMetaObject::invokeMethod(input, "selectAll");
        for (const char key : {'2', '7'})
            QTest::keyClick(m_window.get(), key);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(box->property("value").toInt(), 27);
        // Neither letters nor more than it holds.
        QMetaObject::invokeMethod(input, "selectAll");
        for (const char key : {'x', '9', '9'})
            QTest::keyClick(m_window.get(), key);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QVERIFY(box->property("value").toInt() <= 30);
    }

    void aSwitchIsTurnedWithTheKeysTheMouseAndByDragging()
    {
        QObject *button = load(R"(AppSwitch { text: "Exact" })");
        focus(button);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QVERIFY(button->property("checked").toBool());
        click(item(button));
        QVERIFY(!button->property("checked").toBool());

        auto *track = button->property("indicator").value<QQuickItem *>();
        const QPoint left = track->mapToScene({6, track->height() / 2}).toPoint();
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, left);
        for (int step = 1; step <= 6; ++step)
            QTest::mouseMove(m_window.get(), left + QPoint(step * 5, 0));
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, left + QPoint(30, 0));
        QVERIFY(button->property("checked").toBool());

        button->setProperty("enabled", false);
        click(item(button));
        QVERIFY(button->property("checked").toBool());
    }

    void ofRadioButtonsOneIsChosen()
    {
        QObject *both = load(R"(
            Column {
                property alias one: one
                property alias other: other
                AppRadioButton { id: one; text: "One"; checked: true }
                AppRadioButton { id: other; text: "Other" }
            })");
        auto *one = both->property("one").value<QObject *>();
        auto *other = both->property("other").value<QObject *>();
        click(item(other));
        QVERIFY(other->property("checked").toBool());
        QVERIFY(!one->property("checked").toBool());
        focus(one);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QVERIFY(!other->property("checked").toBool());
    }

    void aFieldShowsFocusAndErrors()
    {
        QObject *field = load(R"(AppTextField { width: 200 })");
        const auto border = [&] {
            const auto *ground = field->property("background").value<QObject *>();
            return qvariant_cast<QObject *>(ground->property("border"));
        };
        QCOMPARE(border()->property("width").toReal(), 0.0);
        item(field)->forceActiveFocus();
        QCOMPARE(border()->property("width").toReal(), 2.0);
        const QColor focused = border()->property("color").value<QColor>();
        field->setProperty("invalid", true);
        QVERIFY(border()->property("color").value<QColor>() != focused);
        m_window->contentItem()->forceActiveFocus();
        QVERIFY(border()->property("width").toReal() > 0);
    }

    void aFieldHasTheMenuOfText()
    {
        QObject *field = load(R"(AppTextField { width: 200; text: "Lake Garda" })");
        item(field)->forceActiveFocus();
        QMetaObject::invokeMethod(field, "select", Q_ARG(int, 5), Q_ARG(int, 10));

        choose(field, u"Copy"_s);
        QCOMPARE(QGuiApplication::clipboard()->text(), u"Garda"_s);
        QCOMPARE(field->property("text").toString(), u"Lake Garda"_s);
        QMetaObject::invokeMethod(field, "select", Q_ARG(int, 5), Q_ARG(int, 10));
        choose(field, u"Delete"_s);
        QCOMPARE(field->property("text").toString(), u"Lake "_s);
        choose(field, u"Paste"_s);
        QCOMPARE(field->property("text").toString(), u"Lake Garda"_s);
    }

    void aHiddenOrFixedTextGivesAwayNothing()
    {
        QObject *password = load(R"(AppTextField { width: 200; text: "secret"; echoMode: TextInput.Password })");
        item(password)->forceActiveFocus();
        QMetaObject::invokeMethod(password, "selectAll");
        QObject *menu = openMenu(password);
        QVERIFY(!row(menu, u"Copy"_s)->isEnabled());
        QVERIFY(!row(menu, u"Cut"_s)->isEnabled());
        QVERIFY(row(menu, u"Paste"_s)->isVisible());

        QObject *fixed = load(R"(AppTextField { width: 200; text: "photos.example.com"; readOnly: true })");
        item(fixed)->forceActiveFocus();
        QMetaObject::invokeMethod(fixed, "selectAll");
        menu = openMenu(fixed);
        QVERIFY(row(menu, u"Copy"_s)->isEnabled());
        QVERIFY(!row(menu, u"Paste"_s)->isVisible());
        QVERIFY(!row(menu, u"Delete"_s)->isVisible());
    }

    void anIndicatorHasASizeOfItsOwnAndTakesAnother()
    {
        QObject *busy = load(R"(AppBusyIndicator {})");
        const auto arc = [&] { return item(busy)->childItems().constFirst()->childItems().constFirst()->size(); };
        QCOMPARE(arc(), QSizeF(28, 28));
        item(busy)->setSize({16, 16});
        QCOMPARE(arc(), QSizeF(16, 16));
    }

    void init()
    {
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(600, 400);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
    }

private:
    static QQuickItem *item(QObject *object) { return qobject_cast<QQuickItem *>(object); }
    static QString shownText(QObject *control)
    {
        return control->property("contentItem").value<QObject *>()->property("text").toString();
    }

    QObject *load(const QByteArray &control)
    {
        QQmlComponent component(&m_engine);
        component.setData("import QtQuick\nimport Elea\n" + control, {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        if (!m_root)
            qFatal("%s", qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_root->setPosition({40, 40});
        return m_root.get();
    }

    static QQuickItem *button(QQuickItem *parent, const QString &text)
    {
        for (auto *found : parent->findChildren<QQuickItem *>()) {
            if (found->inherits("QQuickAbstractButton") && found->property("text").toString() == text)
                return found;
        }
        qFatal("no button %s", qPrintable(text));
    }

    void focus(QObject *control)
    {
        item(control)->forceActiveFocus(Qt::TabFocusReason);
        QVERIFY(item(control)->hasActiveFocus());
    }

    void click(QQuickItem *item, Qt::MouseButton button = Qt::LeftButton)
    {
        QTest::mouseClick(m_window.get(), button, {}, item->mapToScene(item->boundingRect().center()).toPoint());
    }

    QObject *openMenu(QObject *field)
    {
        click(item(field), Qt::RightButton);
        const auto find = [&]() -> QObject * {
            for (QObject *child : field->findChildren<QObject *>()) {
                if (child->inherits("QQuickMenu") && child->property("opened").toBool())
                    return child;
            }
            return nullptr;
        };
        if (!QTest::qWaitFor([&] { return find() != nullptr; }))
            qFatal("no menu opened");
        return find();
    }

    static QQuickItem *row(QObject *menu, const QString &text)
    {
        for (int index = 0; index < menu->property("count").toInt(); ++index) {
            QQuickItem *entry = nullptr;
            QMetaObject::invokeMethod(menu, "itemAt", qReturnArg(entry), index);
            if (entry && entry->property("text").toString() == text)
                return entry;
        }
        qFatal("no row %s", qPrintable(text));
    }

    void choose(QObject *field, const QString &text)
    {
        QObject *menu = openMenu(field);
        click(row(menu, text));
        QTRY_VERIFY(!menu->property("visible").toBool());
    }

    QQmlEngine m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
};

QTEST_MAIN(TestControls)
#include "tst_controls.moc"
