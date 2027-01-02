#pragma once

#include "masktool.h"
#include "photoeditor.h"

#include <QAbstractListModel>
#include <QImage>
#include <QPointer>
#include <QTimer>
#include <QtQml/qqmlregistration.h>

#include <atomic>
#include <memory>
#include <optional>
#include <vector>

// What can be made of a part of the photo in an editor at a touch, each with a picture of that photo with it: nothing at
// first, then what suits the part and what the photo has. The sky is looked for as soon as the photo is open, without a
// word of it until someone asks for that.
class Improvements : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    // As for PhotoEditor.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY editorChanged)
    // Whether someone looks at them. Only then pictures are drawn.
    Q_PROPERTY(bool active READ isActive WRITE setActive NOTIFY activeChanged)
    // Whether the server finds the sky of a photo.
    Q_PROPERTY(bool findsSky READ findsSky WRITE setFindsSky NOTIFY findsSkyChanged)
    // Whether the sky can be chosen: it is found, or known by the masks of the photo.
    Q_PROPERTY(bool offersSky READ offersSky NOTIFY changed)
    Q_PROPERTY(State skyState READ skyState NOTIFY changed)
    // What is improved; the whole photo has nothing here.
    Q_PROPERTY(Part part READ part NOTIFY changed)
    Q_PROPERTY(State state READ state NOTIFY changed)
    // Why it Failed.
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY changed)
    // What there is no room for in the photo.
    Q_PROPERTY(MaskTool::Full full READ full NOTIFY changed)
    // Why some do not suit the part, or none of them.
    Q_PROPERTY(QList<int> unsuited READ unsuited NOTIFY changed)
    // The row of the one the photo has; -1 without any.
    Q_PROPERTY(int row READ row NOTIFY changed)
    Q_PROPERTY(Kind kind READ kind NOTIFY changed)
    // 1 to 100, and how strong it began.
    Q_PROPERTY(int strength READ strength NOTIFY changed)
    Q_PROPERTY(int start READ start NOTIFY changed)
    // The first of its masks.
    Q_PROPERTY(int mask READ mask NOTIFY changed)

public:
    enum class Part { Photo, Sky };
    Q_ENUM(Part)

    // Nobody looked for it yet, or there is None in the photo.
    enum class State { Unasked, Searching, Found, None, Failed };
    Q_ENUM(State)

    enum class Kind { Nothing, Bluer, Dramatic, Evening };
    Q_ENUM(Kind)

    enum class Unsuited { White, Dark, Glowing, NoBlue, NoClouds, OnlyBlue, Greenish };
    Q_ENUM(Unsuited)

    enum Role {
        KindRole = Qt::UserRole + 1,
        // Null until it was drawn once.
        PictureRole,
        ChosenRole,
        UsableRole
    };

    explicit Improvements(QObject *parent = nullptr);
    ~Improvements() override;

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    bool isActive() const;
    void setActive(bool active);
    bool findsSky() const;
    void setFindsSky(bool finds);
    bool offersSky() const;
    State skyState() const;
    Part part() const;
    State state() const;
    PhotoLibrary::Problem problem() const;
    MaskTool::Full full() const;
    QList<int> unsuited() const;
    int row() const;
    Kind kind() const;
    int strength() const;
    int start() const;
    int mask() const;

    // Looks for it once more where that failed.
    Q_INVOKABLE void choosePart(Improvements::Part part);
    // Lays what is in a row on the photo, in the place of what it has of this part; takes that away when it is the one.
    Q_INVOKABLE void choose(int row);
    // Of the one the photo has. All until the editor is settled is one step.
    Q_INVOKABLE void setStrength(qreal strength);

    // What came of the search.
    void setAnswer(const PhotoLibrary::SubjectAnswer &answer);

signals:
    void editorChanged();
    void activeChanged();
    void findsSkyChanged();
    void changed();
    // The one the photo had is gone, as it was chosen again.
    void takenAway(Improvements::Kind kind);
    // The masks of the photo have other places now.
    void rearranged();

private:
    using Improvable = std::shared_ptr<const rust::Box<elea::bridge::Improvable>>;
    using Room = std::shared_ptr<const rust::Box<elea::bridge::Darkroom>>;
    using Stage = std::shared_ptr<const rust::Box<elea::bridge::Stage>>;
    using Starts = std::vector<elea::bridge::ImprovementStart>;

    struct Row
    {
        Kind kind = Kind::Nothing;
        bool isUsable = false;
        // It may show the photo as it was a moment ago.
        QImage picture;
        // What the picture is to show; null where nothing is known to show yet.
        Stage stage;
        // What it was drawn of.
        Stage drawn;
        Room room;
    };

    void reopen();
    void follow();
    void search();
    void stopSearch();
    void read();
    void list();
    void draw();
    void lay(Kind kind, int strength, bool held);
    int startOf(Kind kind) const;

    QPointer<PhotoEditor> m_editor;
    // Whether it has a photo, which there is a library for.
    bool m_open = false;
    bool m_active = false;
    bool m_findsSky = false;
    Part m_part = Part::Photo;

    // Where the sky is; null until that is known.
    Improvable m_sky;
    PhotoLibrary::SubjectSearch m_running;
    // Set once the photo was looked at for what suits its sky.
    std::optional<Starts> m_starts;
    // Tells that look apart from one at another photo.
    quint64 m_reading = 0;
    State m_state = State::Unasked;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;

    std::vector<Row> m_rows;
    MaskTool::Full m_full = MaskTool::Full::Nothing;
    // What the photo has of the sky; with a strength of 0 nothing.
    Kind m_laid = Kind::Nothing;
    int m_strength = 0;
    int m_mask = 0;
    // The settings change several times a second while a slider moves.
    QTimer m_rest;
    // Ends the work on what nobody waits for any more.
    std::shared_ptr<std::atomic_bool> m_stopped;
};
