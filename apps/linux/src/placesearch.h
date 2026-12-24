#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QTimer>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

// A place as it is told apart from others of the name: its city, region and country, given as its ISO 3166 code.
QString placeLabel(const QString &city, const QString &region, const QString &countryCode);

// The places the server knows by a name that is being typed.
class PlaceSearch : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library MEMBER m_library)
    // The beginning of the name. Setting it looks for places once typing rests; an empty one ends the search.
    Q_PROPERTY(QString text READ text WRITE setText NOTIFY changed)
    // Those for the text before remain until the new ones are there.
    Q_PROPERTY(Status status READ status NOTIFY changed)
    // Meaningful when the status is Failed.
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY changed)
    // [{label, coordinate}], the best match first.
    Q_PROPERTY(QVariantList places READ places NOTIFY changed)

public:
    enum class Status { None, Searching, Ready, Failed };
    Q_ENUM(Status)

    explicit PlaceSearch(QObject *parent = nullptr);

    QString text() const;
    void setText(const QString &text);
    Status status() const;
    PhotoLibrary::Problem problem() const;
    QVariantList places() const;

    // What the server answered.
    void setResult(const elea::bridge::PlacesResult &result);

signals:
    void changed();

private:
    void search();

    QPointer<PhotoLibrary> m_library;
    QString m_text;
    // Skips answers to searches that were overtaken while they ran.
    quint64 m_generation = 0;
    QTimer m_delay;
    Status m_status = Status::None;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    QVariantList m_places;
};
