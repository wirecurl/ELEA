#include "photoquery.h"

#include "collections.h"

#include <algorithm>

using namespace Qt::StringLiterals;
using elea::bridge::PhotoSearch;

namespace {

constexpr int kMostKeywords = 10;

enum class Part { Collection, Stars, Keywords, Keyword };

struct Filter
{
    Part part;
    QString text;
    // Which one a Part::Keyword is.
    qsizetype keyword = 0;
};

QList<Filter> filtersOf(const PhotoSearch &search)
{
    QList<Filter> filters;
    if (const QString name = collectionName(toQString(search.collection)); !name.isEmpty())
        filters.append({Part::Collection, name});
    if (search.unrated)
        filters.append({Part::Stars, PhotoQuery::tr("Without stars")});
    else if (search.stars > 0)
        filters.append({Part::Stars, PhotoQuery::tr("At least %Ln star(s)", nullptr, search.stars)});

    const QStringList keywords = toStrings(search.keywords);
    if (search.any_keyword && !keywords.isEmpty()) {
        filters.append({Part::Keywords, anyOf(keywords)});
    } else {
        for (qsizetype i = 0; i < keywords.size(); ++i)
            filters.append({Part::Keyword, keywords[i], i});
    }
    return filters;
}

} // namespace

QString describeSearch(const PhotoSearch &search)
{
    QStringList parts;
    if (const QString text = toQString(search.text); !text.isEmpty())
        parts.append(PhotoQuery::tr("“%1”").arg(text));
    for (const Filter &filter : filtersOf(search))
        parts.append(filter.text);
    return parts.join(u"  ·  "_s);
}

QString anyOf(const QStringList &names)
{
    QString any = names.value(0);
    for (const QString &name : names.sliced(std::min<qsizetype>(1, names.size())))
        any = PhotoQuery::tr("%1 or %2").arg(any, name);
    return any;
}

QString PhotoQuery::text() const
{
    return m_text;
}

void PhotoQuery::setText(const QString &text)
{
    if (m_text == text)
        return;
    m_text = text;
    emit changed();
}

bool PhotoQuery::takesFilters() const
{
    return m_takesCollections || m_takesLabels;
}

QString PhotoQuery::collection() const
{
    return m_collection;
}

void PhotoQuery::setCollection(const QString &id)
{
    if (m_collection == id)
        return;
    m_collection = id;
    emit changed();
}

int PhotoQuery::stars() const
{
    return m_stars;
}

void PhotoQuery::setStars(int stars)
{
    if (m_stars == stars)
        return;
    m_stars = stars;
    m_unrated = false;
    emit changed();
}

bool PhotoQuery::unrated() const
{
    return m_unrated;
}

void PhotoQuery::setUnrated(bool unrated)
{
    if (m_unrated == unrated)
        return;
    m_unrated = unrated;
    m_stars = 0;
    emit changed();
}

QStringList PhotoQuery::keywords() const
{
    return m_keywords;
}

void PhotoQuery::setKeywords(const QStringList &keywords)
{
    if (m_keywords == keywords)
        return;
    m_keywords = keywords;
    emit changed();
}

bool PhotoQuery::allKeywords() const
{
    return m_allKeywords;
}

void PhotoQuery::setAllKeywords(bool all)
{
    if (m_allKeywords == all)
        return;
    m_allKeywords = all;
    emit changed();
}

int PhotoQuery::mostKeywords()
{
    return kMostKeywords;
}

QStringList PhotoQuery::filters() const
{
    QStringList texts;
    for (const Filter &filter : filtersOf(search()))
        texts.append(filter.text);
    return texts;
}

void PhotoQuery::remove(int index)
{
    const QList<Filter> filters = filtersOf(search());
    if (index < 0 || index >= filters.size())
        return;
    switch (const Filter &filter = filters[index]; filter.part) {
    case Part::Collection:
        setCollection({});
        break;
    case Part::Stars:
        setUnrated(false);
        setStars(0);
        break;
    case Part::Keywords:
        setKeywords({});
        break;
    case Part::Keyword: {
        QStringList keywords = m_keywords;
        keywords.removeAt(filter.keyword);
        setKeywords(keywords);
        break;
    }
    }
}

void PhotoQuery::clearFilters()
{
    setCollection({});
    setUnrated(false);
    setStars(0);
    setKeywords({});
}

QString PhotoQuery::id() const
{
    return toQString(elea::bridge::search_id(search()));
}

QString PhotoQuery::title() const
{
    return describeSearch(search());
}

PhotoSearch PhotoQuery::search() const
{
    PhotoSearch search{};
    search.text = rust::String(m_text.toStdString());
    if (m_takesCollections)
        search.collection = rust::String(m_collection.toStdString());
    if (m_takesLabels) {
        search.stars = std::uint8_t(m_stars);
        search.unrated = m_unrated;
        for (const QString &keyword : m_keywords)
            search.keywords.push_back(rust::String(keyword.toStdString()));
        search.any_keyword = !m_allKeywords && m_keywords.size() > 1;
    }
    return search;
}
