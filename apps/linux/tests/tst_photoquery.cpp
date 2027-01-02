#include "photoquery.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

// A search, and the dialog for what narrows it, with the keywords the test sets, as nobody is signed in.
class TestPhotoQuery : public QObject
{
    Q_OBJECT

private slots:
    void sayWhatIsSetAndTakeItOut()
    {
        PhotoQuery query;
        QCOMPARE(query.filters(), QStringList());
        QCOMPARE(query.id(), QString());
        query.setText(u"100 %1 beach"_s);
        QCOMPARE(query.id(), u"100 %1 beach"_s);
        QCOMPARE(query.title(), u"“100 %1 beach”"_s);
        query.setText({});

        query.setCollection(u"selfies"_s);
        query.setStars(3);
        query.setKeywords({u"Zoo"_s, u"100 %2"_s});
        QCOMPARE(query.filters(), (QStringList{u"Selfies"_s, u"At least 3 star(s)"_s, u"Zoo"_s, u"100 %2"_s}));
        QCOMPARE(query.title(), u"Selfies  ·  At least 3 star(s)  ·  Zoo  ·  100 %2"_s);
        const QString all = query.id();
        query.setAllKeywords(false);
        QCOMPARE(query.filters(), (QStringList{u"Selfies"_s, u"At least 3 star(s)"_s, u"Zoo or 100 %2"_s}));
        QVERIFY2(query.id() != all, "each has its own results");

        query.remove(3);
        QCOMPARE(query.filters().size(), 3);
        query.remove(2);
        query.remove(0);
        QCOMPARE(query.filters(), QStringList{u"At least 3 star(s)"_s});
        query.remove(0);
        QCOMPARE(query.id(), QString());
        query.setAllKeywords(true);
        query.setKeywords({u"a"_s, u"b"_s, u"c"_s});
        query.remove(1);
        QCOMPARE(query.keywords(), (QStringList{u"a"_s, u"c"_s}));

        query.setText(u"beach"_s);
        query.setCollection(u"selfies"_s);
        query.setUnrated(true);
        query.clearFilters();
        QCOMPARE(query.filters(), QStringList());
        QCOMPARE(query.id(), u"beach"_s);
    }

    void noStarsAndSomeAreOneOrTheOther()
    {
        PhotoQuery query;
        query.setStars(2);
        query.setUnrated(true);
        QCOMPARE(query.stars(), 0);
        QCOMPARE(query.filters(), QStringList{u"Without stars"_s});
        query.setStars(1);
        QVERIFY(!query.unrated());
        QCOMPARE(query.filters(), QStringList{u"At least 1 star(s)"_s});
        query.setUnrated(true);
        query.remove(0);
        QCOMPARE(query.filters(), QStringList());
    }

    void whatTheServerDoesNotKnowIsLeftOutUntilItDoes()
    {
        PhotoQuery query;
        query.setCollection(u"selfies"_s);
        query.setStars(3);
        query.setKeywords({u"Zoo"_s});
        query.setProperty("takesLabels", false);
        QCOMPARE(query.filters(), QStringList{u"Selfies"_s});
        QVERIFY(query.takesFilters());
        query.setProperty("takesCollections", false);
        QVERIFY(!query.takesFilters());
        QCOMPARE(query.id(), QString());
        query.setProperty("takesLabels", true);
        QVERIFY(query.takesFilters());
        QCOMPARE(query.filters(), (QStringList{u"At least 3 star(s)"_s, u"Zoo"_s}));
    }

    void theDialogSetsThem()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(&library);
        QQmlEngine engine;
        QQuickWindow window;
        window.resize(1000, 800);
        QQmlComponent component(&engine);
        component.setData("import QtQuick\nimport Elea\nItem {\n width: 1000; height: 800\n"
                          " property alias query: query\n property alias dialog: dialog\n"
                          " PhotoQuery { id: query }\n SearchFiltersDialog { id: dialog; query: query }\n}",
                          {});
        const std::unique_ptr<QQuickItem> root(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(root, qPrintable(component.errorString()));
        root->setParentItem(window.contentItem());
        m_window = &window;
        auto *query = root->property("query").value<PhotoQuery *>();
        auto *dialog = root->property("dialog").value<QObject *>();
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));
        QVERIFY(QMetaObject::invokeMethod(dialog, "open"));
        QTRY_VERIFY(dialog->property("opened").toBool());

        click(u"star4"_s);
        QCOMPARE(query->stars(), 4);
        click(u"unrated"_s);
        QVERIFY(query->unrated() && query->stars() == 0);
        click(u"unrated"_s);
        QCOMPARE(query->filters(), QStringList());

        QTRY_VERIFY(says(u"No photo in your library has a keyword yet."_s));
        QVERIFY(!named(u"keywordsMatch"_s)->isVisible());
        query->setKeywords({u"Zoo"_s, u"Meer"_s});
        QTRY_VERIFY(named(u"keywordsMatch"_s)->isVisible());
        QVERIFY(says(u"How many of these keywords a photo has"_s) && says(u"All of them"_s));
        click(u"chosenKeyword"_s);
        QTRY_COMPARE(query->keywords(), QStringList{u"Meer"_s});

        QQuickItem *field = named(u"keywordField"_s);
        field->setProperty("text", u"nobody has it"_s);
        QTRY_VERIFY(says(u"No keyword found"_s));
        field->forceActiveFocus();
        QTest::keyClick(&window, Qt::Key_Return);
        QCOMPARE(query->keywords(), QStringList{u"Meer"_s});
        QVERIFY(dialog->property("visible").toBool());

        QStringList ten;
        for (int i = 0; i < query->mostKeywords(); ++i)
            ten.append(QString::number(i));
        query->setKeywords(ten);
        QTRY_VERIFY(says(u"No more than 10 can be chosen."_s));
        QVERIFY(!field->isEnabled());
    }

private:
    QList<QQuickItem *> items() const
    {
        QList<QQuickItem *> found{m_window->contentItem()};
        for (qsizetype i = 0; i < found.size(); ++i)
            found.append(found[i]->childItems());
        return found;
    }

    QQuickItem *named(const QString &name) const
    {
        for (QQuickItem *item : items()) {
            if (item->objectName() == name)
                return item;
        }
        qFatal("No %s", qPrintable(name));
    }

    bool says(const QString &text) const
    {
        return std::ranges::any_of(items(), [&text](const QQuickItem *item) {
            return item->isVisible() && item->inherits("QQuickText") && item->property("text") == text;
        });
    }

    void click(const QString &name) const
    {
        // Lays out what still waits for the next frame, with which the dialog grows and moves.
        static_cast<void>(m_window->grabWindow());
        const QQuickItem *item = named(name);
        QTest::mouseClick(m_window, Qt::LeftButton, {}, item->mapToScene({item->width() / 2, item->height() / 2}).toPoint());
    }

    QQuickWindow *m_window = nullptr;
};

QTEST_MAIN(TestPhotoQuery)
#include "tst_photoquery.moc"
