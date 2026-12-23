#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QRectF>
#include <QStringList>
#include <QTimer>
#include <QVariant>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

// Who is who in the photos of an Elea account: what the user decides about it, and what only the server knows.
// A person is a map {id, name, hidden, shared, count, cover} as in PhotoLibrary::people.
class People : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    // What to ask the server, now and again whenever the library changes.
    Q_PROPERTY(Question question READ question WRITE setQuestion NOTIFY questionChanged)
    // How asking went. What was answered before stays while it is asked again, and when that fails.
    Q_PROPERTY(Status status READ status NOTIFY answered)
    // Meaningful when the status is Failed.
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY answered)
    // The answer to Question.Search: whether the server looks for faces, whether the user may change that, and how
    // many suggestions wait.
    Q_PROPERTY(bool searching READ searching NOTIFY answered)
    Q_PROPERTY(bool admin READ admin NOTIFY answered)
    Q_PROPERTY(int suggestionCount READ suggestionCount NOTIFY answered)
    // The answer to Question.Suggestions: [{person, faces, count}], faces that may be a person's, and [{one, other}],
    // two people who may be one.
    Q_PROPERTY(QVariantList suggestedFaces READ suggestedFaces NOTIFY answered)
    Q_PROPERTY(QVariantList alike READ alike NOTIFY answered)

public:
    enum class Question { Nothing, Search, Suggestions };
    Q_ENUM(Question)
    enum class Status { None, Asking, Ready, Failed };
    Q_ENUM(Status)

    explicit People(QObject *parent = nullptr);

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    Question question() const;
    void setQuestion(Question question);
    Status status() const;
    PhotoLibrary::Problem problem() const;
    bool searching() const;
    bool admin() const;
    int suggestionCount() const;
    QVariantList suggestedFaces() const;
    QVariantList alike() const;

    // Who somebody of either library may be: its people with a name, by name, but for one.
    Q_INVOKABLE QVariantList choices(bool shared, const QString &except) const;
    // A name as a reader compares it, whatever its case and accents.
    Q_INVOKABLE static QString fold(const QString &name);
    // Undefined when the person is gone.
    Q_INVOKABLE QVariant find(const QString &id) const;
    // Outside the trash, the largest first.
    Q_INVOKABLE QStringList facesOf(const QString &id) const;

    // Each decision shows at once and reaches the server in the background. It returns what undo() takes back, empty
    // when nothing changed, or undefined when it could not be made; then the library's changeFailed() says why.
    // An empty name takes the name away.
    Q_INVOKABLE QVariant rename(const QString &id, const QString &name);
    Q_INVOKABLE QVariant hide(const QString &id, bool hidden);
    // Only once the user confirmed it.
    Q_INVOKABLE QVariant merge(const QString &id, const QString &other);
    Q_INVOKABLE QVariant keepApart(const QString &id, const QString &other);
    // Of faces by their ids.
    Q_INVOKABLE QVariant create(const QStringList &faces, const QString &name);
    Q_INVOKABLE QVariant assign(const QString &id, const QStringList &faces);
    Q_INVOKABLE QVariant reject(const QString &id, const QStringList &faces);
    // Marks somebody the server did not find, at a place in parts of the photo: the person or, without one, somebody new
    // with this name. geometry names the picture the place is in, as AssetInfo has it.
    Q_INVOKABLE QVariant add(qint64 key, const QRectF &place, const QString &geometry, const QString &person,
                             const QString &name);
    // Moves a frame a user drew.
    Q_INVOKABLE QVariant move(const QString &face, const QRectF &place, const QString &geometry);
    // The face is none.
    Q_INVOKABLE QVariant dismiss(const QString &face);
    // Of a person's faces in photos and in the rest of their stacks.
    Q_INVOKABLE QVariant createFrom(const QString &person, const QList<qint64> &keys, const QString &name);
    Q_INVOKABLE QVariant assignFrom(const QString &person, const QList<qint64> &keys, const QString &id);
    Q_INVOKABLE QVariant rejectIn(const QString &person, const QList<qint64> &keys);
    // False when it could not be made.
    Q_INVOKABLE bool setCover(const QString &id, const QString &face);
    Q_INVOKABLE void undo(const QString &undo);

    // What the server answered.
    void setSearch(const elea::bridge::PeopleStatus &answer);
    void setSuggestions(const elea::bridge::PeopleSuggestions &answer);

signals:
    void libraryChanged();
    void questionChanged();
    void answered();

private:
    // The people of every library, whichever the timelines show.
    QVariantList everyone() const;
    void restart();
    void ask();
    void finish(elea::bridge::ErrorKind error);
    QVariant keep(const elea::bridge::PeopleEdit &edit);

    QPointer<PhotoLibrary> m_library;
    Question m_question = Question::Nothing;
    // Skips answers to questions that were overtaken while they ran.
    quint64 m_generation = 0;
    QTimer m_delay;
    Status m_status = Status::None;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    bool m_searching = false;
    bool m_admin = false;
    int m_suggestionCount = 0;
    QVariantList m_suggestedFaces;
    QVariantList m_alike;
};
