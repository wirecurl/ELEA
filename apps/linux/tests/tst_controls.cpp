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

#include <algorithm>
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
        int seen = 0;
        for (const Block &block : blocks()) {
            const QString look = looks.value(block.type);
            if (look.isEmpty())
                continue;
            ++seen;
            QVERIFY2(block.has(look), qPrintable(u"%1: a %2 without a look of the app"_s.arg(block.where, block.type)));
        }
        QVERIFY(seen > 20);
    }

    // Qt takes a text for markup that looks like it, fetches what that names, and an & in a control for a shortcut.
    void everyTextIsPlain()
    {
        static const QStringList buttons{u"Button"_s,      u"CheckBox"_s,    u"CheckDelegate"_s,  u"DelayButton"_s, u"ItemDelegate"_s,
                                         u"MenuBarItem"_s, u"MenuItem"_s,    u"RadioButton"_s,    u"RadioDelegate"_s,
                                         u"RoundButton"_s, u"Switch"_s,      u"SwitchDelegate"_s, u"TabButton"_s,   u"ToolButton"_s};
        // By what a control draws its text, or its rows, where Qt would do it.
        static const QHash<QString, QString> drawn = [] {
            QHash<QString, QString> drawn;
            for (const QString &type : buttons)
                drawn.insert(type, u"contentItem"_s);
            drawn.insert(u"ComboBox"_s, u"delegate"_s);
            drawn.insert(u"Dialog"_s, u"header"_s);
            drawn.insert(u"GroupBox"_s, u"label"_s);
            drawn.insert(u"Menu"_s, u"delegate"_s);
            return drawn;
        }();
        int seen = 0;
        for (const Block &block : blocks()) {
            if (block.type == u"Label" || block.type == u"Text") {
                ++seen;
                QVERIFY2(block.own.contains(u"textFormat: Text.PlainText"_s),
                         qPrintable(u"%1: use AppLabel, as a %2 takes a name for markup"_s.arg(block.where, block.type)));
            }
            QVERIFY2(!QStringList({u"ToolTip"_s, u"IconLabel"_s, u"MnemonicLabel"_s}).contains(block.type),
                     qPrintable(u"%1: a %2 takes a name for markup"_s.arg(block.where, block.type)));
            const QString part = drawn.value(block.type);
            QVERIFY2(part.isEmpty() || block.has(part),
                     qPrintable(u"%1: a %2 without its own %3 takes a name for markup"_s.arg(block.where, block.type, part)));
            QVERIFY2(!(buttons.contains(block.type) || block.type == u"AbstractButton") || block.has(u"Accessible.name"_s),
                     qPrintable(u"%1: a %2 without its own name drops an & for screen readers"_s.arg(block.where, block.type)));
            for (const QString &line : block.own)
                QVERIFY2(!line.startsWith(u"textFormat:") || line.endsWith(u".PlainText"), qPrintable(block.where));
        }
        QVERIFY(seen > 0);
    }

    void aCardSaysAllOfItsNotesAtItsUsualSize()
    {
        QObject *card = load(uR"(
            Card {
                width: 224
                caption: "All my clips"
                detail: "1 Objekt  ·  Dezember 2026"
                mark: "zap"
                markText: "Smartes Album"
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

    // Compiled QML leaves out what is read and not used, and then the binding does not follow it.
    void noBindingReadsAValueInVain()
    {
        static const QRegularExpression vain(uR"(^ *void [\w.]+;?$)"_s, QRegularExpression::MultilineOption);
        QStringList with;
        QDirIterator files(QStringLiteral(ELEA_QML_DIR), {u"*.qml"_s});
        while (files.hasNext()) {
            QFile file(files.next());
            QVERIFY(file.open(QIODevice::ReadOnly));
            if (vain.match(QString::fromUtf8(file.readAll())).hasMatch())
                with.append(files.fileName());
        }
        QCOMPARE(with, QStringList());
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
    // An object of a QML file, with the lines at its own level.
    struct Block
    {
        QString where;
        QString type;
        QStringList own;

        bool has(const QString &property) const
        {
            return std::ranges::any_of(own, [&](const QString &line) { return line.startsWith(property + u':'); });
        }
    };

    static QList<Block> blocks()
    {
        static const QRegularExpression opening(uR"(^( *)(?:component \w+: |[\w.]+: )?([A-Z]\w*) \{(.*))"_s);
        QList<Block> blocks;
        QDirIterator files(QStringLiteral(ELEA_QML_DIR), {u"*.qml"_s});
        while (files.hasNext()) {
            QFile file(files.next());
            if (!file.open(QIODevice::ReadOnly))
                qFatal("%s cannot be read", qPrintable(file.fileName()));
            const QStringList lines = QString::fromUtf8(file.readAll()).split(u'\n');
            for (qsizetype line = 0; line < lines.size(); ++line) {
                const QRegularExpressionMatch match = opening.match(lines[line]);
                if (!match.hasMatch())
                    continue;
                Block block{u"%1:%2"_s.arg(file.fileName(), QString::number(line + 1)), match.captured(2), {}};
                const QString indent = match.captured(1);
                if (match.captured(3).isEmpty()) {
                    for (qsizetype inner = line + 1; inner < lines.size() && lines[inner] != indent + u'}'; ++inner) {
                        const QString text = lines[inner].mid(indent.size() + 4);
                        if (lines[inner].startsWith(indent + u"    "_s) && !text.startsWith(u' '))
                            block.own.append(text);
                    }
                } else {
                    for (const QString &part : match.captured(3).chopped(match.captured(3).endsWith(u'}') ? 1 : 0).split(u';'))
                        block.own.append(part.trimmed());
                }
                blocks.append(block);
            }
        }
        return blocks;
    }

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
