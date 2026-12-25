#pragma once

#include <QObject>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

// The people, places, albums and collections whose names match a search: every word typed must start a word
// of the name, ignoring case and accents, so "kla abs" finds "1. Klasse Abschied".
class Suggestions : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QString query READ query WRITE setQuery NOTIFY queryChanged)
    // As PhotoLibrary lists them.
    Q_PROPERTY(QVariantList allPeople READ allPeople WRITE setAllPeople NOTIFY sourcesChanged)
    Q_PROPERTY(QVariantList allPlaces READ allPlaces WRITE setAllPlaces NOTIFY sourcesChanged)
    Q_PROPERTY(QVariantList allAlbums READ allAlbums WRITE setAllAlbums NOTIFY sourcesChanged)
    Q_PROPERTY(QVariantList allCollections READ allCollections WRITE setAllCollections NOTIFY sourcesChanged)
    // Named people only.
    Q_PROPERTY(QVariantList people READ people NOTIFY changed)
    Q_PROPERTY(QVariantList places READ places NOTIFY changed)
    Q_PROPERTY(QVariantList albums READ albums NOTIFY changed)
    Q_PROPERTY(QVariantList collections READ collections NOTIFY changed)

public:
    explicit Suggestions(QObject *parent = nullptr);

    QString query() const;
    void setQuery(const QString &query);
    QVariantList allPeople() const;
    void setAllPeople(const QVariantList &people);
    QVariantList allPlaces() const;
    void setAllPlaces(const QVariantList &places);
    QVariantList allAlbums() const;
    void setAllAlbums(const QVariantList &albums);
    QVariantList allCollections() const;
    void setAllCollections(const QVariantList &collections);
    QVariantList people() const;
    QVariantList places() const;
    QVariantList albums() const;
    QVariantList collections() const;

    static bool matches(const QString &name, const QString &query);

signals:
    void queryChanged();
    void sourcesChanged();
    void changed();

private:
    void update();

    QString m_query;
    QVariantList m_allPeople;
    QVariantList m_allPlaces;
    QVariantList m_allAlbums;
    QVariantList m_allCollections;
    QVariantList m_people;
    QVariantList m_places;
    QVariantList m_albums;
    QVariantList m_collections;
};
