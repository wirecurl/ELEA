#include "people.h"

#include <QCollator>
#include <QThreadPool>

#include <algorithm>
#include <memory>

using namespace Qt::StringLiterals;

namespace {

// A sync changes the library many times in a row.
constexpr int kDelayMs = 200;

elea::bridge::FaceChoice faces(const QStringList &ids)
{
    elea::bridge::FaceChoice choice;
    for (const QString &id : ids)
        choice.faces.push_back(id.toStdString());
    return choice;
}

elea::bridge::FaceChoice facesIn(const QString &person, const QList<qint64> &keys)
{
    elea::bridge::FaceChoice choice;
    choice.person = person.toStdString();
    for (const qint64 key : keys)
        choice.keys.push_back(key);
    return choice;
}

elea::bridge::FacePlace toPlace(const QRectF &place)
{
    return {place.x(), place.y(), place.width(), place.height()};
}

} // namespace

People::People(QObject *parent)
    : QObject(parent)
{
    m_delay.setSingleShot(true);
    m_delay.setInterval(kDelayMs);
    connect(&m_delay, &QTimer::timeout, this, &People::ask);
}

PhotoLibrary *People::library() const
{
    return m_library;
}

void People::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    if (m_library)
        m_library->disconnect(this);
    m_library = library;
    if (library) {
        connect(library, &PhotoLibrary::changed, this, &People::restart);
        connect(library, &PhotoLibrary::libraryFilterChanged, this, &People::restart);
        // Reachable again after the last question failed.
        connect(library, &PhotoLibrary::problemChanged, this, [this] {
            if (m_status == Status::Failed && m_library->problem() == PhotoLibrary::Problem::None)
                restart();
        });
    }
    emit libraryChanged();
    restart();
}

People::Question People::question() const
{
    return m_question;
}

void People::setQuestion(Question question)
{
    if (m_question == question)
        return;
    m_question = question;
    emit questionChanged();
    restart();
}

People::Status People::status() const
{
    return m_status;
}

PhotoLibrary::Problem People::problem() const
{
    return m_problem;
}

bool People::searching() const
{
    return m_searching;
}

bool People::admin() const
{
    return m_admin;
}

int People::suggestionCount() const
{
    return m_suggestionCount;
}

QVariantList People::suggestedFaces() const
{
    return m_suggestedFaces;
}

QVariantList People::alike() const
{
    return m_alike;
}

QVariantList People::everyone() const
{
    QVariantList people;
    if (!m_library)
        return people;
    try {
        for (const auto &person : m_library->bridge().all_people())
            people.append(toVariant(person));
    } catch (const rust::Error &) {
        // The store is unreadable; there is nobody to show until the next change.
    }
    return people;
}

QVariantList People::choices(bool shared, const QString &except) const
{
    QVariantList people = everyone();
    const auto text = [](const QVariant &person, const QString &key) { return person.toMap().value(key).toString(); };
    people.removeIf([&](const QVariant &person) {
        return text(person, u"name"_s).isEmpty() || text(person, u"id"_s) == except
            || person.toMap().value(u"shared"_s).toBool() != shared;
    });
    QCollator collator;
    // Without a language set, upper case would come before all lower case.
    collator.setCaseSensitivity(Qt::CaseInsensitive);
    std::ranges::stable_sort(people, [&](const QVariant &one, const QVariant &other) {
        return collator.compare(text(one, u"name"_s), text(other, u"name"_s)) < 0;
    });
    return people;
}

QString People::fold(const QString &name)
{
    QString folded = name.trimmed().normalized(QString::NormalizationForm_KD);
    folded.removeIf([](QChar character) { return character.isMark(); });
    return folded.toCaseFolded();
}

QVariant People::find(const QString &id) const
{
    for (const QVariant &person : everyone()) {
        if (person.toMap().value(u"id"_s) == id)
            return person;
    }
    return {};
}

QStringList People::facesOf(const QString &id) const
{
    QStringList faces;
    if (!m_library)
        return faces;
    try {
        for (const auto &face : m_library->bridge().faces_of(toRust(id.toUtf8())))
            faces.append(toQString(face));
    } catch (const rust::Error &) {
        // As in everyone().
    }
    return faces;
}

QVariant People::rename(const QString &id, const QString &name)
{
    return m_library ? keep(m_library->bridge().rename_person(toRust(id.toUtf8()), toRust(name.trimmed().toUtf8()))) : QVariant();
}

QVariant People::hide(const QString &id, bool hidden)
{
    return m_library ? keep(m_library->bridge().hide_person(toRust(id.toUtf8()), hidden)) : QVariant();
}

QVariant People::merge(const QString &id, const QString &other)
{
    return m_library ? keep(m_library->bridge().merge_people(toRust(id.toUtf8()), toRust(other.toUtf8()))) : QVariant();
}

QVariant People::keepApart(const QString &id, const QString &other)
{
    return m_library ? keep(m_library->bridge().keep_people_apart(toRust(id.toUtf8()), toRust(other.toUtf8()))) : QVariant();
}

QVariant People::create(const QStringList &ids, const QString &name)
{
    return m_library ? keep(m_library->bridge().create_person(faces(ids), toRust(name.trimmed().toUtf8()))) : QVariant();
}

QVariant People::assign(const QString &id, const QStringList &ids)
{
    return m_library ? keep(m_library->bridge().assign_faces(toRust(id.toUtf8()), faces(ids))) : QVariant();
}

QVariant People::reject(const QString &id, const QStringList &ids)
{
    return m_library ? keep(m_library->bridge().reject_faces(toRust(id.toUtf8()), faces(ids))) : QVariant();
}

QVariant People::createFrom(const QString &person, const QList<qint64> &keys, const QString &name)
{
    return m_library ? keep(m_library->bridge().create_person(facesIn(person, keys), toRust(name.trimmed().toUtf8()))) : QVariant();
}

QVariant People::assignFrom(const QString &person, const QList<qint64> &keys, const QString &id)
{
    return m_library ? keep(m_library->bridge().assign_faces(toRust(id.toUtf8()), facesIn(person, keys))) : QVariant();
}

QVariant People::rejectIn(const QString &person, const QList<qint64> &keys)
{
    return m_library ? keep(m_library->bridge().reject_faces(toRust(person.toUtf8()), facesIn(person, keys))) : QVariant();
}

QVariant People::add(qint64 key, const QRectF &place, const QString &geometry, const QString &person, const QString &name)
{
    return m_library ? keep(m_library->bridge().add_face(key, toPlace(place), toRust(geometry.toUtf8()), toRust(person.toUtf8()),
                                                         toRust(name.trimmed().toUtf8())))
                     : QVariant();
}

QVariant People::move(const QString &face, const QRectF &place, const QString &geometry)
{
    return m_library ? keep(m_library->bridge().move_face(toRust(face.toUtf8()), toPlace(place), toRust(geometry.toUtf8())))
                     : QVariant();
}

QVariant People::dismiss(const QString &face)
{
    return m_library ? keep(m_library->bridge().dismiss_face(toRust(face.toUtf8()))) : QVariant();
}

bool People::setCover(const QString &id, const QString &face)
{
    return m_library && m_library->report(m_library->bridge().set_person_cover(toRust(id.toUtf8()), toRust(face.toUtf8())));
}

void People::undo(const QString &undo)
{
    if (m_library)
        m_library->report(m_library->bridge().undo_people_edit(toRust(undo.toUtf8())));
}

QVariant People::keep(const elea::bridge::PeopleEdit &edit)
{
    return m_library->report({edit.error, edit.message}) ? QVariant(toQString(edit.undo)) : QVariant();
}

void People::restart()
{
    ++m_generation;
    if (!m_library || m_question == Question::Nothing) {
        m_delay.stop();
        return;
    }
    if (m_status == Status::None) {
        m_status = Status::Asking;
        emit answered();
        ask();
    } else {
        m_delay.start();
    }
}

void People::ask()
{
    if (!m_library)
        return;
    const elea::bridge::Library *bridge = &m_library->bridge();
    PhotoLibrary *library = m_library;
    // The library outlives its workers; this object may not.
    const auto answer = [library, self = QPointer<People>(this), generation = m_generation](auto take) {
        QMetaObject::invokeMethod(
            library, [self, generation, take = std::move(take)] {
                if (self && self->m_generation == generation)
                    take(*self);
            },
            Qt::QueuedConnection);
    };
    if (m_question == Question::Search) {
        library->workers().start([bridge, answer] {
            answer([status = bridge->people_status()](People &self) { self.setSearch(status); });
        });
    } else {
        library->workers().start([bridge, answer] {
            auto suggestions = std::make_shared<elea::bridge::PeopleSuggestions>(bridge->people_suggestions());
            answer([suggestions](People &self) { self.setSuggestions(*suggestions); });
        });
    }
}

void People::setSearch(const elea::bridge::PeopleStatus &answer)
{
    if (answer.error == elea::bridge::ErrorKind::None) {
        m_searching = answer.enabled;
        m_admin = answer.admin;
        m_suggestionCount = int(answer.suggestions);
    }
    finish(answer.error);
}

void People::setSuggestions(const elea::bridge::PeopleSuggestions &answer)
{
    if (answer.error == elea::bridge::ErrorKind::None) {
        m_suggestedFaces.clear();
        for (const auto &suggested : answer.faces) {
            QStringList faces;
            for (const auto &face : suggested.faces)
                faces.append(toQString(face));
            m_suggestedFaces.append(QVariantMap{{u"person"_s, toVariant(suggested.person)}, {u"faces"_s, faces}, {u"count"_s, suggested.count}});
        }
        m_alike.clear();
        for (const auto &pair : answer.alike)
            m_alike.append(QVariantMap{{u"one"_s, toVariant(pair.one)}, {u"other"_s, toVariant(pair.other)}});
    }
    finish(answer.error);
}

void People::finish(elea::bridge::ErrorKind error)
{
    m_problem = toProblem(error);
    m_status = m_problem == PhotoLibrary::Problem::None ? Status::Ready : Status::Failed;
    emit answered();
}
