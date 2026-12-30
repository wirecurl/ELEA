#pragma once

#include "fullpicture.h"
#include "photoeditor.h"

#include <QAbstractListModel>
#include <QImage>
#include <QPointer>
#include <QStringList>
#include <QTimer>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

#include <atomic>
#include <memory>
#include <optional>
#include <vector>

// What a photo can show: its versions in their order, after what it shows now if that is none of them, and last the
// original. The one that is picked is drawn to be looked at in place of the photo, which changes nothing until it is
// chosen.
class PhotoVersions : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    // As for PhotoEditor.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    // -1 for none.
    Q_PROPERTY(qint64 key READ key WRITE setKey NOTIFY keyChanged)
    // Whether someone looks at them. Only then they are drawn.
    Q_PROPERTY(bool open READ isOpen WRITE setOpen NOTIFY openChanged)
    // Whether there is anything to choose from.
    Q_PROPERTY(bool offered READ isOffered NOTIFY listed)
    // Whether any is kept under a name.
    Q_PROPERTY(bool kept READ isKept NOTIFY listed)
    // How many are ticked to be copied: what the photo shows until another choice is made.
    Q_PROPERTY(int ticked READ ticked NOTIFY listed)
    // Of the version that the photo shows; empty when it shows none.
    Q_PROPERTY(QString shownName READ shownName NOTIFY listed)
    // The row of what the photo shows while that is neither a version nor the original; else -1.
    Q_PROPERTY(int unnamed READ unnamed NOTIFY listed)
    // The row of the one that is looked at: what the photo shows until another is picked.
    Q_PROPERTY(int picked READ picked NOTIFY listed)
    // Whether the photo can show that one instead.
    Q_PROPERTY(bool choosable READ isChoosable NOTIFY listed)
    // What to see in place of the photo; null while that shows itself.
    Q_PROPERTY(FullPicture *picture READ picture NOTIFY looked)
    Q_PROPERTY(Note note READ note NOTIFY looked)

public:
    // What there is to say of the one that is looked at. Unknown: only a later version can draw it.
    enum class Note { None, Loading, Failed, Unknown };
    Q_ENUM(Note)

    enum Role {
        NameRole = Qt::UserRole + 1,
        // Whether it has that name by the user.
        NamedRole,
        // Null until it is drawn.
        PictureRole,
        // Whether the photo shows as this.
        ShownRole,
        PickedRole,
        TickedRole,
        // One that only a later version knows goes along where the photo shows it, as everyone sees what that is.
        CopiableRole
    };

    using State = rust::Box<elea::bridge::PhotoState>;

    explicit PhotoVersions(QObject *parent = nullptr);
    ~PhotoVersions() override;

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    qint64 key() const;
    void setKey(qint64 key);
    bool isOpen() const;
    void setOpen(bool open);
    bool isOffered() const;
    bool isKept() const;
    int ticked() const;
    QString shownName() const;
    int unnamed() const;
    int picked() const;
    bool isChoosable() const;
    FullPicture *picture() const;
    Note note() const;
    QStringList names() const;
    // What a state is kept as; empty for nothing.
    QString nameOf(const elea::bridge::PhotoState &state) const;

    Q_INVOKABLE void pick(int row);
    // Or takes the tick away.
    Q_INVOKABLE void tick(int row);
    // Begins anew with what the photo shows.
    Q_INVOKABLE void tickShown();
    // What is ticked, in the order of the rows; nothing for only what the photo shows, which needs no versions.
    std::vector<std::shared_ptr<const State>> toCopy() const;
    // Has the photo show what is picked. {count, undo} as Library.turn() returns them; undefined when it failed.
    Q_INVOKABLE QVariant choose();
    // The photo itself shows what was chosen by now.
    Q_INVOKABLE void letGo();

    // Whether each of these was done; when not, the library says why.
    // Keeps what the photo shows.
    Q_INVOKABLE bool keep(const QString &name);
    bool keep(const QString &name, const elea::bridge::PhotoState &state);
    Q_INVOKABLE bool rename(const QString &from, const QString &to);
    // What Library.restoreVersion() takes; undefined when it failed.
    Q_INVOKABLE QVariant drop(const QString &name);

    // A name to begin with for what the photo shows: that of its look, or the first number that is free.
    Q_INVOKABLE QString suggestedName() const;
    QString suggestedName(const elea::bridge::PhotoState &state, const QStringList &taken) const;
    // {own, suggested, isEarlierUnnamed} for what saving would make of the photo: the name it has already, one to begin
    // with, and whether what it has shown so far needs one to be kept, too.
    Q_INVOKABLE QVariantMap saving(PhotoEditor *editor) const;
    // The name for that beside a new version of this name; empty if there is no room for both.
    Q_INVOKABLE QString earlierBeside(const QString &name) const;
    // Why a name can't be given to a state without one, or in place of another; empty if it can.
    Q_INVOKABLE QString problemOf(const QString &name) const;
    Q_INVOKABLE QString problemOf(const QString &name, const QString &inPlaceOf) const;
    // Says that a name is taken from the state that has it, if one has.
    Q_INVOKABLE QString moved(const QString &name) const;

    // Lists what the library has of a photo.
    void setStates(rust::Box<elea::bridge::PhotoStates> states);
    // Shows what was drawn of the one that is picked; null if that failed.
    void setPicture(const QImage &image);

signals:
    void libraryChanged();
    void keyChanged();
    void openChanged();
    void listed();
    void looked();

private:
    enum class Place { Now, Named, Original };

    struct Row
    {
        Place place;
        // Of a version.
        QString name;
        std::shared_ptr<const State> state;
        bool isShown;
        QImage picture = {};

        bool isAt(const Row &other) const { return place == other.place && name == other.name; }
    };

    void read();
    void follow();
    void list(std::vector<Row> rows);
    void look();
    void clearLook(Note note);
    void drawPicked();
    void drawTiles();
    void retry();
    QString titleOf(const Row &row) const;
    bool isTicked(const Row &row) const;
    static bool isCopiable(const Row &row);

    QPointer<PhotoLibrary> m_library;
    qint64 m_key = -1;
    bool m_open = false;
    std::optional<rust::Box<elea::bridge::PhotoStates>> m_states;
    std::vector<Row> m_rows;
    // The one that was picked, by its place.
    std::optional<std::pair<Place, QString>> m_place;
    // Those that were ticked, by what they are: that is what was looked at.
    std::optional<std::vector<std::shared_ptr<const State>>> m_ticked;

    std::unique_ptr<FullPicture> m_picture;
    // What the picture is of.
    std::shared_ptr<const State> m_drawn;
    // What is being drawn.
    std::shared_ptr<const State> m_wanted;
    // What could not be drawn.
    std::shared_ptr<const State> m_failed;
    Note m_note = Note::None;
    QTimer m_rest;
    // End the work on what nobody waits for any more.
    std::shared_ptr<std::atomic_bool> m_pictureStopped;
    std::shared_ptr<std::atomic_bool> m_tilesStopped;
};
