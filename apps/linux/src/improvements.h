#pragma once

#include "masktool.h"
#include "photoeditor.h"

#include <QAbstractListModel>
#include <QImage>
#include <QPointer>
#include <QTimer>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

#include <atomic>
#include <memory>
#include <optional>
#include <vector>

// What can be made of a part of the photo in an editor at a touch, each with a picture of that photo with it: nothing at
// first, then what suits the part and what the photo has. The sky and then the persons are looked for as soon as the photo
// is open, without a word of it until someone asks for that. What else the photo is of takes the server long, so that is
// looked for only then.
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
    // And whether it tells the persons apart.
    Q_PROPERTY(bool findsPersons READ findsPersons WRITE setFindsPersons NOTIFY findsPersonsChanged)
    // Whether these can be chosen: they are found, or known by the masks of the photo.
    Q_PROPERTY(bool offersSky READ offersSky NOTIFY changed)
    Q_PROPERTY(bool offersSubject READ offersSubject NOTIFY changed)
    Q_PROPERTY(State skyState READ skyState NOTIFY changed)
    Q_PROPERTY(State subjectState READ subjectState NOTIFY changed)
    // Whether the Subject is what else the photo is of, as nobody is in it.
    Q_PROPERTY(bool nobody READ isNobody NOTIFY changed)
    // {everyone, letter, free, chosen, across, cut} of each whom the improvements can be for, where there are several: all
    // of them together, and then each person as MaskTool.persons has them. A small picture is as wide as high.
    Q_PROPERTY(QVariantList people READ people NOTIFY changed)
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
    // The Subject is all persons, one of them or what else the photo is of.
    enum class Part { Photo, Sky, Subject };
    Q_ENUM(Part)

    // Nobody looked for it yet, or there is None in the photo. Full is that masks are of as much as they can be.
    enum class State { Unasked, Searching, Found, None, Failed, Full };
    Q_ENUM(State)

    enum class Kind { Nothing, Bluer, Dramatic, Evening, Brighter, StandOut, GreyAround };
    Q_ENUM(Kind)

    enum class Unsuited { White, Dark, Glowing, NoBlue, NoClouds, OnlyBlue, Greenish, Alone, Colourless };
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
    bool findsPersons() const;
    void setFindsPersons(bool finds);
    bool offersSky() const;
    bool offersSubject() const;
    State skyState() const;
    State subjectState() const;
    bool isNobody() const;
    QVariantList people() const;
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
    // Has the improvements be for one of `people`, and that as well which the photo has.
    Q_INVOKABLE void choosePerson(int index);
    // Lays what is in a row on the photo, in the place of what it has of this part; takes that away when it is the one.
    Q_INVOKABLE void choose(int row);
    // Of the one the photo has. All until the editor is settled is one step.
    Q_INVOKABLE void setStrength(qreal strength);

    // What came of the search for the sky or for what else the photo is of, and of that for the persons.
    void setAnswer(Improvements::Part part, const PhotoLibrary::SubjectAnswer &answer);
    void setAnswer(const PhotoLibrary::PersonsAnswer &answer);

signals:
    void editorChanged();
    void activeChanged();
    void findsSkyChanged();
    void findsPersonsChanged();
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

    // What came of asking the server.
    struct Search
    {
        PhotoLibrary::SubjectSearch running;
        State state = State::Unasked;
        PhotoLibrary::Problem problem = PhotoLibrary::Problem::None;

        void stop();
        // Once more where it failed.
        void retry();
        void end(elea::bridge::SubjectState ended, elea::bridge::ErrorKind error);
    };

    // What improvements are for.
    struct Place
    {
        // Null until that is known.
        Improvable subject = nullptr;
        // Set once the photo was looked at for what suits it.
        std::optional<Starts> starts = std::nullopt;
        // Tells that look apart from one at something else.
        quint64 reading = 0;

        State state() const;
    };

    void reopen();
    void follow();
    void followSky();
    void followSomebody();
    void search(Search Improvements::*which, std::optional<Part> part);
    void read(Place Improvements::*which, Improvable subject);
    void stopAll();
    // Of the chosen part.
    const Place &place() const;
    elea::bridge::Improved improved() const;
    QVariantList placePeople() const;
    void list();
    void draw();
    void lay(const Improvable &subject, Kind kind, int strength, bool held);
    int startOf(Kind kind) const;

    QPointer<PhotoEditor> m_editor;
    // Whether it has a photo, which there is a library for.
    bool m_open = false;
    bool m_active = false;
    bool m_findsSky = false;
    bool m_findsPersons = false;
    Part m_part = Part::Photo;

    Search m_skySearch;
    Place m_sky;
    Search m_personsSearch;
    // Null until they are known.
    PhotoLibrary::PersonsAnswer m_persons;
    // For what else the photo is of, and whether someone wants to improve that or the persons.
    Search m_subjectSearch;
    bool m_isAsked = false;
    Place m_somebody;
    // Whom the user chose last, or whom an improvement was of.
    Improvable m_held;
    // Whether each of the persons can have one, as elea::bridge::ForWhom has it, and whether masks have all the room.
    std::vector<bool> m_free;
    bool m_isFull = false;
    QVariantList m_people;

    std::vector<Row> m_rows;
    MaskTool::Full m_full = MaskTool::Full::Nothing;
    // What the photo has of the chosen part; with a strength of 0 nothing.
    Kind m_laid = Kind::Nothing;
    int m_strength = 0;
    int m_mask = 0;
    // The settings change several times a second while a slider moves.
    QTimer m_rest;
    // Ends the work on what nobody waits for any more.
    std::shared_ptr<std::atomic_bool> m_stopped;
};
