#include "suggestions.h"

#include <algorithm>

using namespace Qt::StringLiterals;

namespace {

constexpr int kPeople = 12;
constexpr int kPlaces = 8;
constexpr int kAlbums = 8;
constexpr int kCollections = 4;

// Lower case without accents, split where letters and digits end: "Marčana-Süd" becomes
// "marcana", "sud".
QStringList words(const QString &text)
{
    QString folded;
    for (const QChar c : text.normalized(QString::NormalizationForm_KD)) {
        if (c.category() == QChar::Mark_NonSpacing)
            continue;
        folded += c.isLetterOrNumber() ? c.toCaseFolded() : u' ';
    }
    return folded.split(u' ', Qt::SkipEmptyParts);
}

QVariantList matching(const QVariantList &items, const QString &field, const QString &query, int limit)
{
    QVariantList found;
    for (const QVariant &item : items) {
        if (found.size() == limit)
            break;
        if (Suggestions::matches(item.toMap().value(field).toString(), query))
            found.append(item);
    }
    return found;
}

// Those whose city is called so in any language, then those in a region or country that is.
QVariantList placesMatching(const QVariantList &places, const QString &query)
{
    const auto isCalled = [&](const QVariant &place, const QString &names) {
        return std::ranges::any_of(place.toMap().value(names).toStringList(),
                                   [&](const QString &name) { return Suggestions::matches(name, query); });
    };
    QVariantList found;
    for (const QString &names : {u"cityNames"_s, u"areaNames"_s}) {
        for (const QVariant &place : places) {
            if (found.size() == kPlaces)
                return found;
            if (isCalled(place, names) && !found.contains(place))
                found.append(place);
        }
    }
    return found;
}

} // namespace

Suggestions::Suggestions(QObject *parent)
    : QObject(parent)
{
}

bool Suggestions::matches(const QString &name, const QString &query)
{
    const QStringList wanted = words(query);
    if (wanted.isEmpty())
        return false;
    const QStringList available = words(name);
    return std::ranges::all_of(wanted, [&](const QString &word) {
        return std::ranges::any_of(available, [&](const QString &part) { return part.startsWith(word); });
    });
}

QString Suggestions::query() const
{
    return m_query;
}

void Suggestions::setQuery(const QString &query)
{
    if (m_query == query)
        return;
    m_query = query;
    emit queryChanged();
    update();
}

QVariantList Suggestions::allPeople() const
{
    return m_allPeople;
}

void Suggestions::setAllPeople(const QVariantList &people)
{
    m_allPeople = people;
    emit sourcesChanged();
    update();
}

QVariantList Suggestions::allPlaces() const
{
    return m_allPlaces;
}

void Suggestions::setAllPlaces(const QVariantList &places)
{
    m_allPlaces = places;
    emit sourcesChanged();
    update();
}

QVariantList Suggestions::allAlbums() const
{
    return m_allAlbums;
}

void Suggestions::setAllAlbums(const QVariantList &albums)
{
    m_allAlbums = albums;
    emit sourcesChanged();
    update();
}

QVariantList Suggestions::allCollections() const
{
    return m_allCollections;
}

void Suggestions::setAllCollections(const QVariantList &collections)
{
    m_allCollections = collections;
    emit sourcesChanged();
    update();
}

QVariantList Suggestions::people() const
{
    return m_people;
}

QVariantList Suggestions::places() const
{
    return m_places;
}

QVariantList Suggestions::albums() const
{
    return m_albums;
}

QVariantList Suggestions::collections() const
{
    return m_collections;
}

void Suggestions::update()
{
    m_people = matching(m_allPeople, u"name"_s, m_query, kPeople);
    m_places = placesMatching(m_allPlaces, m_query);
    m_albums = matching(m_allAlbums, u"name"_s, m_query, kAlbums);
    m_collections = matching(m_allCollections, u"name"_s, m_query, kCollections);
    emit changed();
}
