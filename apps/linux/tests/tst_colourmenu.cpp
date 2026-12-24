#include "photoeditor.h"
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

namespace {

const auto kOnlyPhotos = u"Videos have no settings for light and colour."_s;
const auto kOnlyOne = u"Light and colour can only be copied from a single photo."_s;
const auto kCopyFirst = u"Copy light and colour from a photo first (C)."_s;

} // namespace

class TestColourMenu : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(600, 400);
        QQmlComponent component(m_engine.get());
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                id: root
                property alias menu: menu
                property ColourActions actions: ColourActions {
                    copyKey: "C"
                    pasteKey: "V"
                }
                property var photos: []
                width: 600
                height: 400
                function copy() { root.actions.copy(root.photos) }
                function paste(others) { root.actions.paste(root.photos, others) }
                ColourMenu {
                    id: menu
                    x: 100
                    y: 100
                    actions: root.actions
                    photos: () => root.photos
                }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_menu = m_root->property("menu").value<QObject *>();
        m_actions = m_root->property("actions").value<QObject *>();
        QVERIFY(m_menu && m_actions);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void saysWhatKeepsLightAndColourFromBeingTaken_data()
    {
        QTest::addColumn<int>("photos");
        QTest::addColumn<bool>("copied");
        QTest::addColumn<QString>("copyRefusal");
        QTest::addColumn<QString>("pasteRefusal");
        QTest::newRow("a photo") << 1 << true << QString() << QString();
        QTest::newRow("a photo, nothing copied") << 1 << false << QString() << kCopyFirst;
        QTest::newRow("several") << 3 << true << kOnlyOne << QString();
        QTest::newRow("several, nothing copied") << 3 << false << kOnlyOne << kCopyFirst;
        QTest::newRow("only videos") << 0 << true << kOnlyPhotos << kOnlyPhotos;
        QTest::newRow("only videos, nothing copied") << 0 << false << kOnlyPhotos << kOnlyPhotos;
    }

    void saysWhatKeepsLightAndColourFromBeingTaken()
    {
        QFETCH(const int, photos);
        QFETCH(const bool, copied);
        QFETCH(const QString, copyRefusal);
        QFETCH(const QString, pasteRefusal);
        if (copied)
            copyOne();
        pick(photos);
        QSignalSpy told(m_actions, SIGNAL(told(QString)));
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);

        open();
        QCOMPARE(row("copyColourItem")->isEnabled(), copyRefusal.isEmpty());
        QCOMPARE(row("pasteColourItem")->isEnabled(), pasteRefusal.isEmpty());
        // Said once where it holds for both.
        QCOMPARE(said("copyRefusal"), copyRefusal == pasteRefusal ? QString() : copyRefusal);
        QCOMPARE(said("pasteRefusal"), pasteRefusal);

        // The keys say the same. Where nothing is in the way the library is asked, which nobody is signed in to.
        QMetaObject::invokeMethod(m_root.get(), "copy");
        QCOMPARE(told.value(0).value(0).toString(), copyRefusal);
        told.clear();
        QMetaObject::invokeMethod(m_root.get(), "paste", QVariant(0));
        QCOMPARE(told.value(0).value(0).toString(), pasteRefusal);
        QCOMPARE(failed.count(), int(copyRefusal.isEmpty()) + int(pasteRefusal.isEmpty()));
        QCOMPARE(m_library->hasCopiedColour(), copied);
    }

    void looksAgainEachTimeItOpens()
    {
        pick(1);
        open();
        QVERIFY(!row("pasteColourItem")->isEnabled());
        QMetaObject::invokeMethod(m_menu, "close");
        QTRY_VERIFY(!m_menu->property("visible").toBool());
        copyOne();
        open();
        QVERIFY(row("pasteColourItem")->isEnabled());
        QVERIFY(said("pasteRefusal").isEmpty());
    }

    void tellsWhatWasChosen()
    {
        QSignalSpy copies(m_menu, SIGNAL(copyChosen()));
        QSignalSpy pastes(m_menu, SIGNAL(pasteChosen()));
        copyOne();
        pick(1);
        open();
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(std::pair(copies.count(), pastes.count()), std::pair(1, 0));
        QTRY_VERIFY(!m_menu->property("visible").toBool());

        pick(2);
        open();
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(std::pair(copies.count(), pastes.count()), std::pair(1, 1));
    }

private:
    // Has the library keep light and colour, as the editor does.
    void copyOne() const
    {
        PhotoEditor editor;
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        editor.change([](elea::bridge::Editor &settings) { settings.set_amount(elea::bridge::LightSetting::Contrast, 0, 40); });
        QVERIFY(editor.copyColour());
    }

    void pick(int photos) const
    {
        QVariantList keys;
        for (int key = 1; key <= photos; ++key)
            keys << key;
        m_root->setProperty("photos", keys);
    }

    void open() const
    {
        QMetaObject::invokeMethod(m_menu, "open");
        QTRY_VERIFY(m_menu->property("opened").toBool());
    }

    QQuickItem *row(const char *name) const
    {
        const int count = m_menu->property("count").toInt();
        for (int index = 0; index < count; ++index) {
            QQuickItem *item = nullptr;
            QMetaObject::invokeMethod(m_menu, "itemAt", Q_RETURN_ARG(QQuickItem *, item), Q_ARG(int, index));
            if (item && item->objectName() == QLatin1StringView(name))
                return item;
        }
        qFatal("No row is %s", name);
    }

    QString said(const char *name) const
    {
        const QQuickItem *label = row(name);
        return label->isVisible() ? label->property("text").toString() : QString();
    }

    const QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QObject *m_menu = nullptr;
    QObject *m_actions = nullptr;
};

QTEST_MAIN(TestColourMenu)
#include "tst_colourmenu.moc"
