#include "suggestions.h"

#include <QSignalSpy>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

QVariantList named(const QString &field, const QStringList &names)
{
    QVariantList items;
    for (const QString &name : names)
        items.append(QVariantMap{{field, name}});
    return items;
}

QStringList names(const QVariantList &items, const QString &field)
{
    QStringList result;
    for (const QVariant &item : items)
        result.append(item.toMap().value(field).toString());
    return result;
}

} // namespace

class TestSuggestions : public QObject
{
    Q_OBJECT

private slots:
    void matchesTheStartOfWords_data()
    {
        QTest::addColumn<QString>("name");
        QTest::addColumn<QString>("query");
        QTest::addColumn<bool>("matches");
        QTest::newRow("start") << u"Stuttgart"_s << u"stutt"_s << true;
        QTest::newRow("later word") << u"Ada Lovelace"_s << u"love"_s << true;
        QTest::newRow("every word") << u"1. Klasse Abschied 2026"_s << u"kla abs"_s << true;
        QTest::newRow("one word missing") << u"1. Klasse Abschied 2026"_s << u"kla sommer"_s << false;
        QTest::newRow("inside a word") << u"Stuttgart"_s << u"gart"_s << false;
        QTest::newRow("accents") << u"Marčana"_s << u"marcana"_s << true;
        QTest::newRow("umlaut typed") << u"Tübingen"_s << u"TÜB"_s << true;
        QTest::newRow("punctuation") << u"Leinfelden-Echterdingen"_s << u"echter"_s << true;
        QTest::newRow("blank query") << u"Stuttgart"_s << u"  "_s << false;
        QTest::newRow("no name") << QString() << u"a"_s << false;
    }

    void matchesTheStartOfWords()
    {
        QFETCH(QString, name);
        QFETCH(QString, query);
        QFETCH(bool, matches);
        QCOMPARE(Suggestions::matches(name, query), matches);
    }

    void filtersEachListInItsOrder()
    {
        Suggestions suggestions;
        QSignalSpy changed(&suggestions, &Suggestions::changed);
        suggestions.setAllPeople(named(u"name"_s, {u"Bea Stein"_s, u""_s, u"Stefan"_s}));
        suggestions.setAllPlaces(named(u"city"_s, {u"Stuttgart"_s, u"Esslingen"_s}));
        suggestions.setAllAlbums(named(u"name"_s, {u"Summer"_s, u"Steinbruch"_s}));
        QVERIFY(suggestions.people().isEmpty());

        suggestions.setQuery(u"st"_s);
        QCOMPARE(names(suggestions.people(), u"name"_s), QStringList({u"Bea Stein"_s, u"Stefan"_s}));
        QCOMPARE(names(suggestions.places(), u"city"_s), QStringList({u"Stuttgart"_s}));
        QCOMPARE(names(suggestions.albums(), u"name"_s), QStringList({u"Steinbruch"_s}));
        QCOMPARE(changed.count(), 4);

        suggestions.setQuery(u"st"_s);
        QCOMPARE(changed.count(), 4);
        suggestions.setQuery({});
        QVERIFY(suggestions.places().isEmpty());
    }

    void showsAFewOfEach()
    {
        QStringList cities;
        for (int i = 0; i < 20; ++i)
            cities.append(u"Bad %1"_s.arg(i));
        Suggestions suggestions;
        suggestions.setAllPlaces(named(u"city"_s, cities));
        suggestions.setQuery(u"bad"_s);
        QCOMPARE(names(suggestions.places(), u"city"_s), cities.first(8));
    }
};

QTEST_GUILESS_MAIN(TestSuggestions)
#include "tst_suggestions.moc"
