#pragma once

#include "photolibrary.h"

#include <QAbstractListModel>
#include <QHash>
#include <QPointer>
#include <QStringList>
#include <QtQml/qqmlregistration.h>

#include <optional>

// Which stars and keywords several photos are to have: the keywords as a list, with what each does to them. What was
// not touched stays as it is on each photo.
class LabelDraft : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library MEMBER m_library)
    // How many photos it is about.
    Q_PROPERTY(int photos READ photos NOTIFY changed)
    // So many as all have or are to have, 0 for none and -1 while they differ.
    Q_PROPERTY(int stars READ stars NOTIFY changed)
    // What the stars show nothing of: that they differ. Else empty.
    Q_PROPERTY(QString starsNote READ starsNote NOTIFY changed)
    Q_PROPERTY(QStringList keywords READ keywords NOTIFY changed)
    // Whether there is something to change.
    Q_PROPERTY(bool changes READ changes NOTIFY changed)

public:
    enum Role { NameRole = Qt::UserRole + 1, MarkRole, NoteRole };

    using QAbstractListModel::QAbstractListModel;

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    int photos() const;
    int stars() const;
    QString starsNote() const;
    QStringList keywords() const;
    bool changes() const;

    // Starts anew with what the photos have.
    Q_INVOKABLE void read(const QList<qint64> &keys);
    void setShares(const elea::bridge::LabelShares &shares);
    // As StarsFilter tells it: pressing what is chosen takes the stars away, or leaves them as they were.
    Q_INVOKABLE void chooseStars(int stars, bool unrated);
    // What only some have goes to all, then away from all, and then back to those.
    Q_INVOKABLE void toggle(int row);
    // One that is none of `keywords`, for all.
    Q_INVOKABLE void add(const QString &keyword);
    // As PhotoLibrary::relabel().
    Q_INVOKABLE QVariant save() const;
    elea::bridge::LabelChange change() const;

signals:
    void changed();

private:
    struct Keyword
    {
        QString name;
        // How many photos have it; none for one that was added here.
        int count = 0;
        // Whether all are to have it, or none; nothing leaves it.
        std::optional<bool> belongs;
    };

    // So many as all have, 0 for none; nothing while they differ.
    std::optional<int> common() const;
    Qt::CheckState state(const Keyword &keyword) const;
    QString note(const Keyword &keyword) const;
    QString share(int count) const;

    QPointer<PhotoLibrary> m_library;
    QList<qint64> m_keys;
    int m_photos = 0;
    // How many photos have so many stars, the most stars first.
    QList<std::pair<int, int>> m_shares;
    std::optional<int> m_stars;
    QList<Keyword> m_keywords;
};
