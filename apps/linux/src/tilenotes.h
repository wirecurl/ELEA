#pragma once

#include <QList>
#include <QObject>
#include <QString>
#include <QtQml/qqmlregistration.h>

// A piece of the text a photo was found by, and whether it is what was looked for.
struct FoundPiece
{
    QString text;
    bool found = false;
    bool operator==(const FoundPiece &) const = default;
};

// Knows what FoundNotes writes at the foot of tiles.
class TileNotes : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("")

public:
    using QObject::QObject;

    // Empty for a tile without one.
    virtual QList<FoundPiece> noteOf(qint64 key) const = 0;
    virtual bool hasNotes() const = 0;

signals:
    void notesChanged();
};
