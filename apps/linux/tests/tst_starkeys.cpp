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

// The digits as keys. Nobody is signed in, so what they ask for is refused, which tells that they did.
class TestStarKeys : public QObject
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
        QQmlComponent component(m_engine.get());
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                id: page
                property alias stars: stars
                property alias field: field
                property list<string> said: []
                AppTextField { id: field; width: 100 }
                StarKeys { id: stars; active: true; keys: () => [7]; onTold: text => page.said.push(text) }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_stars = m_root->property("stars").value<QQuickItem *>();
        m_field = m_root->property("field").value<QQuickItem *>();
        m_window->show();
        m_window->requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(m_window.get()));
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void giveStarsFromNoneToFive()
    {
        QSignalSpy refused(m_library.get(), &PhotoLibrary::changeFailed);
        for (int digit = 0; digit <= 9; ++digit)
            QTest::keyClick(m_window.get(), Qt::Key(Qt::Key_0 + digit));
        QCOMPARE(refused.count(), 6);
        QTest::keyClick(m_window.get(), Qt::Key_3, Qt::KeypadModifier);
        QCOMPARE(refused.count(), 7);
        QCOMPARE(said(), QStringList());
    }

    void leaveOtherKeysAndFieldsAlone()
    {
        QSignalSpy refused(m_library.get(), &PhotoLibrary::changeFailed);
        for (const Qt::KeyboardModifier modifier : {Qt::ControlModifier, Qt::AltModifier, Qt::MetaModifier})
            QTest::keyClick(m_window.get(), Qt::Key_4, modifier);
        m_field->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_4);
        QCOMPARE(m_field->property("text").toString(), u"4"_s);
        m_field->setFocus(false);
        m_stars->setProperty("active", false);
        QTest::keyClick(m_window.get(), Qt::Key_4);
        QCOMPARE(refused.count(), 0);
    }

    void sayWhyNothingCanHaveStars()
    {
        QSignalSpy refused(m_library.get(), &PhotoLibrary::changeFailed);
        m_stars->setProperty("blocked", u"Not these."_s);
        QTest::keyClick(m_window.get(), Qt::Key_4);
        QTest::keyClick(m_window.get(), Qt::Key_0);
        QCOMPARE(refused.count(), 0);
        QCOMPARE(said(), (QStringList{u"Not these."_s, u"Not these."_s}));
    }

private:
    QStringList said() const { return m_root->property("said").toStringList(); }

    const QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QQuickItem *m_stars = nullptr;
    QQuickItem *m_field = nullptr;
};

QTEST_MAIN(TestStarKeys)
#include "tst_starkeys.moc"
