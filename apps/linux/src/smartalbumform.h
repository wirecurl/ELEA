#pragma once

#include "photolibrary.h"

#include <QHash>
#include <QObject>
#include <QPointer>
#include <QTimer>
#include <QVariantList>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

// The criteria of a smart album while the user changes them, with what they match. Only the server knows that and what
// there is to choose, so nothing here works offline.
class SmartAlbumForm : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // The enums share value names, so QML names them in full: SmartAlbumForm.Time.Any.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library MEMBER m_library)
    // The album whose criteria these are; empty for a new one.
    Q_PROPERTY(QString album READ album NOTIFY changed)
    // How reading what the form starts from went; the rest holds something only once it is Ready.
    Q_PROPERTY(Status status READ status NOTIFY changed)
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY changed)
    // Somebody or something the criteria named is gone, and is taken out of them already.
    Q_PROPERTY(bool lacksSomething READ lacksSomething NOTIFY changed)
    // There are criteria this version does not know. They stay as they are.
    Q_PROPERTY(bool hasUnknown READ hasUnknown NOTIFY changed)
    // The names of the criteria that say something this version cannot read, as those of the lists and "scope", "time",
    // "kind", "favourites", "collection" and "rating".
    Q_PROPERTY(QStringList unreadable READ unreadable NOTIFY changed)

    // The lists by name: "people", "places", "cameras", "contributors", "albums", "withoutPeople", "withoutPlaces",
    // "keywords". What is chosen are ids, and the keywords themselves, in the order they were chosen.
    Q_PROPERTY(QVariantMap chosen READ chosen NOTIFY changed)
    // What is chosen of each list in words; empty for nothing.
    Q_PROPERTY(QVariantMap summaries READ summaries NOTIFY changed)
    Q_PROPERTY(bool anyPerson READ anyPerson WRITE setAnyPerson NOTIFY changed)
    Q_PROPERTY(Scope scope READ scope WRITE setScope NOTIFY changed)
    Q_PROPERTY(Kind kind READ kind WRITE setKind NOTIFY changed)
    // As PhotoLibrary::collectionChoices has them; empty for any.
    Q_PROPERTY(QString collection READ collection WRITE setCollection NOTIFY changed)
    // At least so many; 0 for any.
    Q_PROPERTY(int stars READ stars WRITE setStars NOTIFY changed)
    // No stars, which leaves `stars` out and the other way round.
    Q_PROPERTY(bool unrated READ unrated WRITE setUnrated NOTIFY changed)
    // All of the keywords instead of at least one; says something only with more than one.
    Q_PROPERTY(bool allKeywords READ allKeywords WRITE setAllKeywords NOTIFY changed)
    Q_PROPERTY(bool favourites READ favourites WRITE setFavourites NOTIFY changed)
    // What was entered for one time stays while another is chosen.
    Q_PROPERTY(Time time READ time WRITE setTime NOTIFY changed)
    Q_PROPERTY(int year READ year WRITE setYear NOTIFY changed)
    // ISO dates, empty for an open end.
    Q_PROPERTY(QString firstDay READ firstDay WRITE setFirstDay NOTIFY changed)
    Q_PROPERTY(QString lastDay READ lastDay WRITE setLastDay NOTIFY changed)
    // The two as the user reads them.
    Q_PROPERTY(QString firstDayText READ firstDayText NOTIFY changed)
    Q_PROPERTY(QString lastDayText READ lastDayText NOTIFY changed)
    Q_PROPERTY(int count READ count WRITE setCount NOTIFY changed)
    Q_PROPERTY(bool inMonths READ inMonths WRITE setInMonths NOTIFY changed)
    Q_PROPERTY(TimeProblem timeProblem READ timeProblem NOTIFY changed)
    // Whether an album can be made of them: there is one, and the time is right.
    Q_PROPERTY(bool complete READ complete NOTIFY changed)

    // What meets the criteria. That of those before remains until the new one is there.
    Q_PROPERTY(Preview preview READ preview NOTIFY previewChanged)
    Q_PROPERTY(PhotoLibrary::Problem previewProblem READ previewProblem NOTIFY previewChanged)
    // -1 until something is known.
    Q_PROPERTY(int matches READ matches NOTIFY previewChanged)
    // The keys of the newest.
    Q_PROPERTY(QVariantList newest READ newest NOTIFY previewChanged)

    // The album is on its way to the server.
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)

public:
    // Newer are criteria in a form that this version neither shows nor changes.
    enum class Status { None, Asking, Ready, Newer, Failed };
    Q_ENUM(Status)
    enum class Scope { All, Personal, Shared };
    Q_ENUM(Scope)
    enum class Kind { Any, Photos, Videos };
    Q_ENUM(Kind)
    enum class Time { Any, Year, Dates, Last };
    Q_ENUM(Time)
    enum class TimeProblem { None, NoDay, Order };
    Q_ENUM(TimeProblem)
    // Incomplete while there is nothing to look for.
    enum class Preview { Incomplete, Asking, Ready, Failed };
    Q_ENUM(Preview)

    explicit SmartAlbumForm(QObject *parent = nullptr);

    QString album() const;
    Status status() const;
    PhotoLibrary::Problem problem() const;
    bool lacksSomething() const;
    bool hasUnknown() const;
    QStringList unreadable() const;
    QVariantMap chosen() const;
    QVariantMap summaries() const;
    bool anyPerson() const;
    void setAnyPerson(bool any);
    Scope scope() const;
    void setScope(Scope scope);
    Kind kind() const;
    void setKind(Kind kind);
    QString collection() const;
    void setCollection(const QString &id);
    int stars() const;
    void setStars(int stars);
    bool unrated() const;
    void setUnrated(bool unrated);
    bool allKeywords() const;
    void setAllKeywords(bool all);
    bool favourites() const;
    void setFavourites(bool favourites);
    Time time() const;
    void setTime(Time time);
    int year() const;
    void setYear(int year);
    QString firstDay() const;
    void setFirstDay(const QString &day);
    QString lastDay() const;
    void setLastDay(const QString &day);
    QString firstDayText() const;
    QString lastDayText() const;
    int count() const;
    void setCount(int count);
    bool inMonths() const;
    void setInMonths(bool inMonths);
    TimeProblem timeProblem() const;
    bool complete() const;
    Preview preview() const;
    PhotoLibrary::Problem previewProblem() const;
    int matches() const;
    QVariantList newest() const;
    bool busy() const;

    // Starts over, with the criteria of an album or, for an empty id, with none.
    Q_INVOKABLE void load(const QString &album);
    Q_INVOKABLE void choose(const QString &list, const QStringList &ids);
    // [{value, label, detail, face}] that the list can name and `text` is found in; face is there for people alone.
    Q_INVOKABLE QVariantList offered(const QString &list, const QString &text) const;
    Q_INVOKABLE void askPreview();
    // Ends in saved(), acceptanceNeeded() or failed(). An album that is there keeps its name.
    Q_INVOKABLE void save(const QString &name, bool acceptsFuturePhotos);

    // What the library answered.
    void setCriteria(const elea::bridge::CriteriaResult &result);
    void setChoices(const elea::bridge::RuleChoices &choices);
    void setPreview(const elea::bridge::CriteriaPreview &preview);

signals:
    void changed();
    void previewChanged();
    void busyChanged();
    void saved(const QString &album);
    // Others see the album, so the user has to accept that they see whatever the new criteria match.
    void acceptanceNeeded();
    void failed(PhotoLibrary::Problem problem, const QString &details);

private:
    struct Choice {
        QString id;
        QString label;
        QString detail;
        QString face;
        // Whatever else it is found by.
        QStringList names;
    };

    template <typename Value>
    void change(Value &field, Value value);
    void edited();
    QList<Choice> choicesOf(const QString &list) const;

    QPointer<PhotoLibrary> m_library;
    QString m_album;
    Status m_status = Status::None;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    elea::bridge::AlbumCriteria m_criteria;
    QHash<QString, QList<Choice>> m_choices;
    // Skips answers that were overtaken, to what the form starts from and to what meets the criteria.
    quint64 m_loads = 0;
    quint64 m_previews = 0;
    QTimer m_delay;
    Preview m_preview = Preview::Incomplete;
    PhotoLibrary::Problem m_previewProblem = PhotoLibrary::Problem::None;
    int m_matches = -1;
    QVariantList m_newest;
    bool m_busy = false;
};
