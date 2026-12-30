#pragma once

#include "photolibrary.h"
#include "tilenotes.h"

#include <QHash>
#include <QList>
#include <QPointer>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

// What guests sent through links to the user's albums, for one page: those files that wait for a decision, or those the
// user refused. Assets.Guests has the same files, and what is said here goes by their keys. Names of guests and albums
// are strangers' words.
class GuestFiles : public TileNotes
{
    Q_OBJECT
    QML_ELEMENT
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    Q_PROPERTY(Filter filter READ filter WRITE setFilter NOTIFY filterChanged)
    // The filter as Assets.scopeId takes it.
    Q_PROPERTY(QString scopeId READ scopeId NOTIFY filterChanged)
    Q_PROPERTY(int count READ count NOTIFY changed)
    // Whether the server told of them at all.
    Q_PROPERTY(bool known READ known NOTIFY changed)
    // Whether nothing says that the server has others by now; only then there is something to decide about.
    Q_PROPERTY(bool current READ current NOTIFY changed)
    Q_PROPERTY(bool loading READ loading NOTIFY loadingChanged)
    // Why they could not be read last.
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY problemChanged)

public:
    enum class Filter { Waiting, Refused };
    Q_ENUM(Filter)
    enum class State { Checking, Ready, Unreadable };
    Q_ENUM(State)

    explicit GuestFiles(QObject *parent = nullptr);
    // Leaves nothing of the files in memory.
    ~GuestFiles() override;

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    Filter filter() const;
    void setFilter(Filter filter);
    QString scopeId() const;
    int count() const;
    bool known() const;
    bool current() const;
    bool loading() const;
    PhotoLibrary::Problem problem() const;

    // Asks the server for them.
    Q_INVOKABLE void load();
    // {state, video, note, called}: what there is to say under it, and what a screen reader calls it. Empty when it is
    // gone, as is the next.
    Q_INVOKABLE QVariantMap fileOf(qint64 key) const;
    // {name, about, times, first, count}: of the batch the file came with, who sent it, which album it is for and through
    // which link, when it came and until when it stays, and where its files are.
    Q_INVOKABLE QVariantMap batchOf(qint64 key) const;
    // Of these files those that can be taken in.
    Q_INVOKABLE QList<qint64> acceptable(const QList<qint64> &keys) const;
    // Why some of them cannot; empty when all can.
    Q_INVOKABLE QString obstacleOf(const QList<qint64> &keys) const;

    // As the server knows them.
    QStringList idsOf(const QList<qint64> &keys) const;
    // The albums they are for, each once.
    QStringList albumsOf(const QList<qint64> &keys) const;

    QList<FoundPiece> noteOf(qint64 key) const override;
    bool hasNotes() const override;

    // Takes what the library has; follow() calls it.
    void setList(const elea::bridge::GuestList &list);

    // The name a guest gave with the hint that it is one, such as "Mia (guest)".
    static QString named(const QString &guest);
    // Cut to where a sentence with it is still read as one.
    static QString withinSentence(const QString &name);

signals:
    void libraryChanged();
    void filterChanged();
    void changed();
    void loadingChanged();
    void problemChanged();

private:
    struct Batch
    {
        QString guest;
        QString about;
        QString album;
        qint64 sentAt = 0;
        qint64 deletedAt = 0;
        int first = 0;
        int count = 0;
    };
    struct File
    {
        QString id;
        size_t batch = 0;
        State state = State::Checking;
        bool video = false;
        QString length;
        QString note;
    };

    void follow();
    void setProblem(PhotoLibrary::Problem problem);
    QString noteFor(const elea::bridge::GuestFile &file, State state) const;

    QPointer<PhotoLibrary> m_library;
    Filter m_filter = Filter::Waiting;
    std::vector<Batch> m_batches;
    QHash<qint64, File> m_files;
    bool m_known = false;
    bool m_current = false;
    bool m_loading = false;
    // Something happened since the question on its way.
    bool m_loadAgain = false;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
};
