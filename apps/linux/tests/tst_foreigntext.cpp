#include "assetinfo.h"
#include "assets.h"
#include "foreigntext.h"
#include "people.h"
#include "smartalbumform.h"
#include "suggestions.h"

#include <QAccessible>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

rust::String text(const QString &value)
{
    return rust::String(value.toStdString());
}

QList<QQuickItem *> below(const QQuickItem *root)
{
    QList<QQuickItem *> found;
    for (QQuickItem *child : root->childItems())
        found << child << below(child);
    return found;
}

} // namespace

// Names others gave, on the places that show them. Those run on an engine that may fetch what it likes, so that the
// texts alone have to see to it that nothing is.
class TestForeignText : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QVERIFY(m_directory.isValid());
        QVERIFY(m_server.listen(QHostAddress::LocalHost));
        m_asked = 0;
        connect(&m_server, &QTcpServer::newConnection, this, &TestForeignText::answer);
        m_names = {u"a<img src='http://127.0.0.1:%1/x.png'>"_s.arg(m_server.serverPort()), u"<b>x</b>"_s, u"R&B"_s};

        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1000, 900);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
        m_server.close();
        disconnect(&m_server, nullptr, this, nullptr);
    }

    // What the rest of the tests look out for.
    void qtFetchesWhatATextNames()
    {
        load("Text { text: NAMES[0] }"_ba);
        QTRY_VERIFY(m_asked > 0);
    }

    void theEngineOfTheAppFetchesNothing()
    {
        guardAgainstForeignText(*m_engine);
        load(R"(
            Item {
                readonly property url address: 'http://127.0.0.1:PORT/x.png'
                Text { textFormat: Text.RichText; text: NAMES[0] }
                Image { id: picture; objectName: "picture"; source: parent.address }
                Component.onCompleted: {
                    const request = new XMLHttpRequest()
                    request.open('GET', address)
                    request.send()
                }
            })");
        const auto *picture = m_root->findChild<QQuickItem *>(u"picture"_s);
        QTRY_COMPARE(picture->property("status").toInt(), 3);
        nothingWasAsked();
    }

    void videosHaveAConnectionOfTheirOwn()
    {
        guardAgainstForeignText(*m_engine);
        load("import QtMultimedia\nItem { MediaPlayer { source: 'http://127.0.0.1:PORT/x.mp4' } }"_ba);
        QTRY_VERIFY(m_asked > 0);
    }

    void anAmpersandIsNoShortcut()
    {
        guardAgainstForeignText(*m_engine);
        load("IconButton { property int clicks: 0; text: NAMES[2]; onClicked: ++clicks }"_ba);
        QTest::keyClick(m_window.get(), Qt::Key_B, Qt::AltModifier);
        QCOMPARE(m_root->property("clicks").toInt(), 0);
    }

    void aButtonAChoiceAndAMenu()
    {
        load(R"(
            Column {
                property alias menu: menu
                property alias box: box
                Repeater {
                    model: NAMES
                    Column {
                        required property string modelData
                        IconButton { text: parent.modelData; iconName: "close" }
                        MainButton { text: parent.modelData }
                        AppSwitch { text: parent.modelData }
                        AppRadioButton { text: parent.modelData }
                        LeadingText { text: parent.modelData }
                        EditSection { name: parent.modelData; width: 300 }
                    }
                }
                AppComboBox {
                    id: box
                    width: 300
                    textRole: "label"
                    valueRole: "value"
                    model: NAMES.map((label, value) => ({ value, label }))
                }
                AppMenu {
                    id: menu
                    AppMenuItem { text: NAMES[0]; hint: NAMES[0] }
                    AppMenuItem { text: NAMES[1]; hint: NAMES[1] }
                    AppMenuItem { objectName: "row"; text: NAMES[2]; hint: NAMES[2] }
                    MenuNote { text: NAMES[0]; width: 200 }
                    MenuNote { text: NAMES[1]; width: 200 }
                    MenuNote { text: NAMES[2]; width: 200 }
                    AppMenu { title: NAMES[0] }
                    AppMenu { title: NAMES[1] }
                    AppMenu { title: NAMES[2] }
                }
            })");
        areAllThere(6);
        auto *rows = m_root->property("box").value<QObject *>()->property("popup").value<QObject *>();
        open(rows);
        areAllThere(7);
        QMetaObject::invokeMethod(rows, "close");
        QTRY_VERIFY(!rows->property("visible").toBool());
        // As a row, the hint of one, a note, and the row of a submenu.
        open(m_root->property("menu").value<QObject *>());
        areAllThere(10);
    }

    void aScreenReaderHearsAnAmpersand()
    {
        QAccessible::setActive(true);
        load(R"(
            Column {
                IconButton { objectName: "button"; text: NAMES[2] }
                AppMenuItem { objectName: "row"; text: NAMES[2] }
                AppSwitch { objectName: "switch"; text: NAMES[2] }
                ChoiceRow { objectName: "choice"; text: NAMES[2] }
            })");
        for (const QString &name : {u"button"_s, u"row"_s, u"switch"_s, u"choice"_s}) {
            QAccessibleInterface *heard = QAccessible::queryAccessibleInterface(m_root->findChild<QObject *>(name));
            QVERIFY2(heard, qPrintable(name));
            QVERIFY2(heard->text(QAccessible::Name) == u"R&B", qPrintable(name));
        }
    }

    void theTipOfTheApp()
    {
        QQmlComponent component(m_engine.get());
        component.loadFromModule("Elea", "Main");
        const std::unique_ptr<QObject> main(component.create());
        QVERIFY2(main, qPrintable(component.errorString()));
        auto *window = qobject_cast<QQuickWindow *>(main.get());
        QVERIFY(window && QTest::qWaitForWindowExposed(window));
        for (const QString &name : m_names) {
            const std::unique_ptr<QQuickItem> button(create("IconButton { iconName: 'close' }"_ba));
            button->setProperty("tip", name);
            button->setParentItem(window->contentItem());
            QTest::mouseMove(window, QPoint(500, 500));
            QTest::mouseMove(window, button->mapToScene(button->boundingRect().center()).toPoint());
            QTRY_COMPARE(plain(window->contentItem()).count(name), 1);
        }
        nothingWasAsked();
    }

    void theKeywordsOfAPhoto()
    {
        load("Item { property alias info: info; property alias dialog: dialog\n AssetInfo { id: info }\n"
             " LabelsDialog { id: dialog; info: info } }"_ba);
        m_root->property("info").value<AssetInfo *>()->setLabels(labels());
        auto *dialog = m_root->property("dialog").value<QObject *>();
        open(dialog);
        areAllThere(1);
        auto *field = item(u"keywordField"_s);
        for (const QString &name : m_names) {
            field->setProperty("text", QString(name + u'2'));
            QTRY_VERIFY(plain().contains(u"Add “%1”"_s.arg(name + u'2')));
        }
        nothingWasAsked();
    }

    void theInfoOfAPhoto()
    {
        load(R"(
            Item {
                property alias assets: panel.assets
                property alias info: panel.info
                Item { id: photo }
                InfoPanel {
                    id: panel
                    width: 340
                    height: contentHeight
                    source: photo
                    backdrop: photo
                    assets: Assets {}
                    index: 0
                    info: AssetInfo {}
                    actions: PersonActions {}
                    canLabel: true
                }
            })");
        rust::Vec<elea::bridge::AssetRow> rows;
        rows.push_back({7, 1'714'572'300, 1'714'572'300, 1.5F, 0x808080, 0, 0, 0, 0});
        m_root->property("assets").value<Assets *>()->setRows(rows);
        auto *info = m_root->property("info").value<AssetInfo *>();
        info->setLabels(labels());
        elea::bridge::PhotoFaces faces{{}, true, {}};
        elea::bridge::Details details;
        for (const QString &name : m_names) {
            details.people.push_back({text(name), text(name)});
            faces.faces.push_back({text(name), text(name), text(name), {0.1, 0.1, 0.1, 0.1}, false});
        }
        info->setFaces(faces);
        for (const QString &name : m_names) {
            // Each is one field of the file; what it says of the camera and the place is joined from several.
            details.file_name = text(name);
            details.lens_model = text(name);
            details.camera_model = text(name);
            details.city = text(name);
            info->setResult({elea::bridge::ErrorKind::None, {}, details});
            info->setOrigin({true, true, text(name), text(name)});
            QTRY_VERIFY(plain().contains(name));
            allArePlain();
            const QStringList all = plain();
            // File name, lens, camera, place, who added it, keywords and the people or faces.
            QVERIFY2(std::ranges::count_if(all, [&](const QString &shown) { return shown.contains(name); }) >= 6,
                     qPrintable(all.join(u'\n')));
        }
        QVERIFY(plain().contains(m_names.join(u" · "_s)) || plain().contains(m_names.join(u", "_s)));
        nothingWasAsked();
    }

    void theMenuOfAFace()
    {
        load("Item { property alias menu: menu\n PersonActions { id: people }\n FaceMenu { id: menu; actions: people } }"_ba);
        auto *menu = m_root->property("menu").value<QObject *>();
        for (const QString &name : m_names) {
            menu->setProperty("face", QVariantMap{{u"name"_s, name}, {u"person"_s, u"1"_s}, {u"suggested"_s, u"2"_s},
                                                  {u"suggestedName"_s, name}});
            open(menu);
            QVERIFY(plain().contains(u"Yes, %1"_s.arg(name)));
            QVERIFY(plain().contains(u"Show photos of %1"_s.arg(name)));
            allArePlain();
            QMetaObject::invokeMethod(menu, "close");
            QTRY_VERIFY(!menu->property("visible").toBool());
        }
        nothingWasAsked();
    }

    void theCriteriaOfASmartAlbum()
    {
        load("Item { width: 1000; height: 900\n property alias dialog: dialog\n SmartAlbumDialog { id: dialog } }"_ba);
        auto *dialog = m_root->property("dialog").value<QObject *>();
        auto *form = m_root->findChild<SmartAlbumForm *>();
        if (form == nullptr)
            form = dialog->findChild<SmartAlbumForm *>();
        QVERIFY(form);
        QMetaObject::invokeMethod(dialog, "askCriteria",
                                  Q_ARG(QVariant, (QVariantMap{{u"id"_s, u"1"_s}, {u"name"_s, m_names[0]}})));
        QVERIFY(m_library->workers().waitForDone(10'000));
        QCoreApplication::processEvents();
        elea::bridge::RuleChoices choices{};
        elea::bridge::CriteriaResult set{elea::bridge::ErrorKind::None, {}, elea::bridge::new_criteria()};
        for (const QString &name : m_names) {
            elea::bridge::PersonSummary person{};
            person.id = text(name);
            person.name = text(name);
            person.count = 1;
            choices.people.push_back(person);
            choices.keywords.push_back(text(name));
            set.criteria.people.push_back(text(name));
            set.criteria.keywords.push_back(text(name));
        }
        form->setChoices(choices);
        form->setCriteria(set);
        QTRY_VERIFY(plain().contains(u"Criteria of “%1”"_s.arg(m_names[0])));
        const QStringList shown = plain();
        QVERIFY2(std::ranges::count_if(shown, [this](const QString &words) {
                     return std::ranges::all_of(m_names, [&](const QString &name) { return words.contains(name); });
                 }) >= 2,
                 qPrintable(shown.join(u'\n')));
        allArePlain();
        for (const QString &list : {u"people"_s, u"keywords"_s}) {
            QMetaObject::invokeMethod(item(list), "clicked");
            QTRY_VERIFY(std::ranges::all_of(m_names, [this](const QString &name) { return plain().contains(name); }));
            allArePlain();
            QTest::keyClick(m_window.get(), Qt::Key_Escape);
            QTRY_VERIFY(!plain().contains(m_names[1]));
        }
        nothingWasAsked();
    }

    void aSearchAndWhatItFinds()
    {
        load("SearchPage { width: 1000; height: 900 }"_ba);
        QVariantList named;
        for (const QString &name : m_names)
            named.append(QVariantMap{{u"id"_s, name}, {u"name"_s, name}, {u"cover"_s, 0}, {u"count"_s, 1}});
        auto *suggestions = m_root->findChild<Suggestions *>();
        QVERIFY(suggestions);
        suggestions->setAllAlbums(named);
        QQuickItem *field = nullptr;
        for (QQuickItem *child : below(m_root.get())) {
            if (child->inherits("QQuickTextField"))
                field = child;
        }
        QVERIFY(field);
        for (const QString &name : m_names) {
            field->setProperty("text", name);
            QTRY_VERIFY(plain().contains(u"Photos matching “%1”"_s.arg(name)));
            QTRY_VERIFY(plain().contains(name));
            allArePlain();
        }
        nothingWasAsked();
    }

    void theAlbums()
    {
        load("AlbumsPage { width: 1000; height: 900 }"_ba);
        QVariantList albums;
        for (const QString &name : m_names)
            albums.append(QVariantMap{{u"id"_s, name}, {u"name"_s, name}, {u"cover"_s, 0}, {u"count"_s, 1},
                                      {u"smart"_s, false}, {u"about"_s, QStringList{name}}});
        m_root->setProperty("model", albums);
        areAllThere(2);
    }

private:
    void answer()
    {
        while (QTcpSocket *socket = m_server.nextPendingConnection()) {
            ++m_asked;
            socket->disconnectFromHost();
        }
    }

    // What the QML of a test calls NAMES and PORT is what init() says.
    std::unique_ptr<QQuickItem> create(const QByteArray &qml)
    {
        QStringList names;
        for (const QString &name : m_names)
            names.append(uR"("%1")"_s.arg(name));
        QQmlComponent component(m_engine.get());
        QByteArray source = qml;
        source.replace("NAMES", '[' + names.join(u", "_s).toUtf8() + ']');
        source.replace("PORT", QByteArray::number(m_server.serverPort()));
        component.setData("import QtQuick\nimport Elea\n" + source, {});
        std::unique_ptr<QQuickItem> item(qobject_cast<QQuickItem *>(component.create()));
        if (!item)
            qFatal("%s", qPrintable(component.errorString()));
        return item;
    }

    void load(const QByteArray &qml)
    {
        m_root = create(qml);
        m_root->setParentItem(m_window->contentItem());
    }

    static void open(QObject *popup)
    {
        QMetaObject::invokeMethod(popup, "open");
        QTRY_VERIFY(popup->property("opened").toBool());
    }

    QQuickItem *item(const QString &name) const
    {
        const QList<QQuickItem *> all = below(m_window->contentItem());
        const auto found = std::ranges::find(all, name, &QObject::objectName);
        if (found == all.end())
            qFatal("No %s", qPrintable(name));
        return *found;
    }

    // The texts that show and are drawn as they are written.
    static QStringList plain(const QQuickItem *root)
    {
        QStringList texts;
        for (const QQuickItem *item : below(root)) {
            if (item->isVisible() && item->inherits("QQuickText") && item->property("textFormat").toInt() == Qt::PlainText)
                texts.append(item->property("text").toString());
        }
        return texts;
    }
    QStringList plain() const { return plain(m_window->contentItem()); }

    void allArePlain() const
    {
        for (const QQuickItem *item : below(m_window->contentItem())) {
            // Those of an empty field are words of the app.
            if (item->inherits("QQuickText") && !item->inherits("QQuickPlaceholderText"))
                QVERIFY2(item->property("textFormat").toInt() == Qt::PlainText, qPrintable(item->property("text").toString()));
        }
    }

    void areAllThere(qsizetype times)
    {
        allArePlain();
        for (const QString &name : m_names)
            QTRY_VERIFY2(plain().count(name) >= times, qPrintable(name + u'\n' + plain().join(u'\n')));
        nothingWasAsked();
    }

    void nothingWasAsked()
    {
        QTest::qWait(150);
        QCOMPARE(m_asked, 0);
    }

    elea::bridge::PhotoLabels labels() const
    {
        elea::bridge::PhotoLabels labels{true, 3, {}};
        for (const QString &name : m_names)
            labels.keywords.push_back(text(name));
        return labels;
    }

    const QTemporaryDir m_directory;
    QTcpServer m_server;
    int m_asked = 0;
    // An address, markup, and what Qt takes for a shortcut.
    QStringList m_names;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
};

QTEST_MAIN(TestForeignText)
#include "tst_foreigntext.moc"
