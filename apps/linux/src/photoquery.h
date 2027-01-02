#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QString>
#include <QStringList>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

// What a search says in words: its text in quotation marks, then each of its filters.
QString describeSearch(const elea::bridge::PhotoSearch &search);

// Names of which one is enough, with an "or" between them.
QString anyOf(const QStringList &names);

// A search for photos: words, and filters that narrow it or do without words.
class PhotoQuery : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QString text READ text WRITE setText NOTIFY changed)
    // What the server does not know is neither searched by nor told, and comes back once it does.
    Q_PROPERTY(bool takesCollections MEMBER m_takesCollections NOTIFY changed)
    Q_PROPERTY(bool takesLabels MEMBER m_takesLabels NOTIFY changed)
    // Any of these. Read one by one in a binding, the second may still have to be set and set off that binding again.
    Q_PROPERTY(bool takesFilters READ takesFilters NOTIFY changed)
    // The id of the collection the search stays within; empty for everything.
    Q_PROPERTY(QString collection READ collection WRITE setCollection NOTIFY changed)
    // At least so many, 0 for any.
    Q_PROPERTY(int stars READ stars WRITE setStars NOTIFY changed)
    // No stars, which leaves `stars` out and the other way round.
    Q_PROPERTY(bool unrated READ unrated WRITE setUnrated NOTIFY changed)
    Q_PROPERTY(QStringList keywords READ keywords WRITE setKeywords NOTIFY changed)
    // All of the keywords instead of at least one.
    Q_PROPERTY(bool allKeywords READ allKeywords WRITE setAllKeywords NOTIFY changed)
    // As many as the server takes.
    Q_PROPERTY(int mostKeywords READ mostKeywords CONSTANT)
    // The filters in words, in the order remove() counts them.
    Q_PROPERTY(QStringList filters READ filters NOTIFY changed)
    // What the search is called in the scope of Assets, empty for none, and in words.
    Q_PROPERTY(QString id READ id NOTIFY changed)
    Q_PROPERTY(QString title READ title NOTIFY changed)

public:
    using QObject::QObject;

    QString text() const;
    void setText(const QString &text);
    bool takesFilters() const;
    QString collection() const;
    void setCollection(const QString &id);
    int stars() const;
    void setStars(int stars);
    bool unrated() const;
    void setUnrated(bool unrated);
    QStringList keywords() const;
    void setKeywords(const QStringList &keywords);
    bool allKeywords() const;
    void setAllKeywords(bool all);
    static int mostKeywords();
    QStringList filters() const;
    QString id() const;
    QString title() const;

    Q_INVOKABLE void remove(int index);
    // Leaves the text.
    Q_INVOKABLE void clearFilters();

signals:
    void changed();

private:
    elea::bridge::PhotoSearch search() const;

    QString m_text;
    bool m_takesCollections = true;
    bool m_takesLabels = true;
    QString m_collection;
    int m_stars = 0;
    bool m_unrated = false;
    QStringList m_keywords;
    bool m_allKeywords = true;
};
