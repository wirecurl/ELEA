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

class TestHidden : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        m_directory = std::make_unique<QTemporaryDir>();
        QVERIFY(m_directory->isValid());
        // The library the views reach as a singleton. Nobody is signed in to it, so it refuses everything.
        m_library = std::make_unique<PhotoLibrary>(m_directory->filePath(u"data"_s), m_directory->filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1200, 800);
        QQmlComponent component(m_engine.get());
        component.setData("import Elea\nShell { width: 1200; height: 800; focus: true }", {});
        m_shell.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_shell, qPrintable(component.errorString()));
        m_shell->setParentItem(m_window->contentItem());
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
        m_window->requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(m_window.get()));
    }

    void cleanup()
    {
        m_shell.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void opensWithThePasswordAlone()
    {
        openArea();
        auto *password = find(u"hiddenPassword"_s);
        auto *unlock = find(u"hiddenUnlock"_s);
        auto *problem = find(u"hiddenProblem"_s);
        QVERIFY(find(u"hiddenClosed"_s)->isVisible());
        QVERIFY(!find(u"lockButton"_s)->isVisible());
        QVERIFY(!find(u"pageSlideshowButton"_s)->isVisible());
        QVERIFY(!unlock->isEnabled());
        QVERIFY(!problem->isVisible());

        QTRY_VERIFY(password->hasActiveFocus());
        for (const char key : {'s', 'e', 'c', 'r', 'e', 't'})
            QTest::keyClick(m_window.get(), key);
        QVERIFY(!password->property("displayText").toString().contains(u"secret"_s));
        QVERIFY(unlock->isEnabled());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_VERIFY(problem->isVisible());
        QVERIFY(!problem->property("text").toString().isEmpty());
        QVERIFY(find(u"hiddenClosed"_s)->isVisible());

        // What went wrong was the last password, not the next one.
        QTest::keyClick(m_window.get(), 'x');
        QVERIFY(!problem->isVisible());
    }

    void offersWhatCanBeDoneThere_data()
    {
        QTest::addColumn<QList<quint32>>("flags");
        QTest::addColumn<bool>("forGood");
        constexpr quint32 kTrashed = 1 << 4;
        QTest::newRow("not in the trash") << QList<quint32>{0, 0} << false;
        QTest::newRow("some in the trash") << QList<quint32>{0, kTrashed} << false;
        QTest::newRow("all in the trash") << QList<quint32>{kTrashed, kTrashed} << true;
    }

    void offersWhatCanBeDoneThere()
    {
        QFETCH(const QList<quint32>, flags);
        QFETCH(const bool, forGood);
        openArea();
        // What the area is a part of keeps a trash; nobody is signed in here.
        QVERIFY(page()->setProperty("keepsTrash", true));
        fill(flags);
        // As once the area is open; closed, the password has the keys.
        auto *timeline = find(u"timeline"_s);
        timeline->forceActiveFocus();
        auto *selection = timeline->property("selection").value<QObject *>();
        QVERIFY(selection);
        QMetaObject::invokeMethod(selection, "selectAll");
        QTRY_VERIFY(find(u"unhideAction"_s)->isVisible());
        QVERIFY(!find(u"favoriteAction"_s)->isVisible());

        QTest::keyClick(m_window.get(), Qt::Key_Delete);
        auto *trash = page()->findChild<QObject *>(u"trashDialog"_s);
        auto *deletion = page()->findChild<QObject *>(u"deleteDialog"_s);
        QVERIFY(trash && deletion);
        QTRY_VERIFY((forGood ? deletion : trash)->property("opened").toBool());
        QVERIFY(!(forGood ? trash : deletion)->property("visible").toBool());
        if (!forGood) {
            QCOMPARE(trash->property("keys").toList().size(), flags.count(0U));
            QVERIFY(trash->property("text").toString().contains(u"go on seeing them here"));
        }
    }

    void nothingIsHiddenBeforeTheAnswer()
    {
        fill({0, 0, 0});
        auto *dialog = page()->findChild<QObject *>(u"hideDialog"_s);
        QVERIFY(dialog);
        const QSignalSpy refused(m_library.get(), &PhotoLibrary::changeFailed);
        dialog->setProperty("keys", QVariantList{1, 2});
        QMetaObject::invokeMethod(dialog, "open");
        // Without a server the dialog says that it cannot know who else is affected, and still hides.
        QTRY_VERIFY(dialog->property("acceptable").toBool());
        QVERIFY(dialog->property("title").toString().contains(u"2"));
        QVERIFY(dialog->property("text").toString().contains(u"doesn’t answer"));
        QCOMPARE(refused.size(), 0);
        QMetaObject::invokeMethod(dialog, "accept");
        QCOMPARE(refused.size(), 1);
    }

private:
    QQuickItem *page() const { return m_shell->property("page").value<QQuickItem *>(); }

    QQuickItem *find(const QString &name) const
    {
        auto *item = page()->findChild<QQuickItem *>(name);
        if (!item)
            qFatal("no %s on the page", qPrintable(name));
        return item;
    }

    void openArea()
    {
        QVERIFY(QMetaObject::invokeMethod(m_shell.get(), "open", QVariant(int(Assets::Scope::Hidden)), QVariant(QString()),
                                          QVariant(u"Hidden"_s)));
        QTRY_VERIFY(page()->property("current").toBool());
    }

    void fill(const QList<quint32> &flags)
    {
        rust::Vec<elea::bridge::AssetRow> rows;
        for (qsizetype i = 0; i < flags.size(); ++i) {
            const qint64 taken = 1'797'681'600 - i * 60;
            rows.push_back({i + 1, taken, taken, 1.5F, 0x808080, flags[i], 0, 0, 0});
        }
        page()->findChild<Assets *>()->setRows(rows);
    }

    std::unique_ptr<QTemporaryDir> m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_shell;
};

QTEST_MAIN(TestHidden)
#include "tst_hidden.moc"
