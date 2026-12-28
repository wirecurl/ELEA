#include "smartalbumform.h"

#include "assetinfo.h"
#include "countries.h"
#include "datetexts.h"
#include "household.h"
#include "librarycall.h"
#include "people.h"
#include "photoquery.h"
#include "placesearch.h"

#include <QCollator>
#include <QDate>
#include <QLocale>

#include <algorithm>
#include <optional>
#include <utility>

using namespace Qt::StringLiterals;

namespace {

using elea::bridge::AlbumCriteria;
using elea::bridge::Criterion;
using elea::bridge::RuleKind;
using elea::bridge::RuleScope;
using elea::bridge::RuleTime;

// Not every step is worth asking the server while the user chooses.
constexpr int kDelayMs = 300;

constexpr int kUsualMonths = 12;

const QList<std::pair<QString, rust::Vec<rust::String> AlbumCriteria::*>> &lists()
{
    static const QList<std::pair<QString, rust::Vec<rust::String> AlbumCriteria::*>> lists{
        {u"people"_s, &AlbumCriteria::people},
        {u"places"_s, &AlbumCriteria::places},
        {u"cameras"_s, &AlbumCriteria::cameras},
        {u"contributors"_s, &AlbumCriteria::contributors},
        {u"albums"_s, &AlbumCriteria::albums},
        {u"withoutPeople"_s, &AlbumCriteria::without_people},
        {u"withoutPlaces"_s, &AlbumCriteria::without_places},
        {u"keywords"_s, &AlbumCriteria::keywords},
    };
    return lists;
}

QString nameOf(Criterion criterion)
{
    switch (criterion) {
    case Criterion::Scope:
        return u"scope"_s;
    case Criterion::People:
        return u"people"_s;
    case Criterion::WithoutPeople:
        return u"withoutPeople"_s;
    case Criterion::Time:
        return u"time"_s;
    case Criterion::Places:
        return u"places"_s;
    case Criterion::WithoutPlaces:
        return u"withoutPlaces"_s;
    case Criterion::Kind:
        return u"kind"_s;
    case Criterion::Favourites:
        return u"favourites"_s;
    case Criterion::Cameras:
        return u"cameras"_s;
    case Criterion::Contributors:
        return u"contributors"_s;
    case Criterion::Albums:
        return u"albums"_s;
    case Criterion::Collection:
        return u"collection"_s;
    case Criterion::Rating:
        return u"rating"_s;
    case Criterion::Keywords:
        return u"keywords"_s;
    }
    return {};
}

QString toIso(bool known, int julianDay)
{
    return known ? QDate::fromJulianDay(julianDay).toString(Qt::ISODate) : QString();
}

QString toText(bool known, int julianDay)
{
    const QLocale locale;
    return known ? locale.toString(QDate::fromJulianDay(julianDay), dateFormat(locale)) : QString();
}

} // namespace

SmartAlbumForm::SmartAlbumForm(QObject *parent)
    : QObject(parent)
    , m_criteria(elea::bridge::new_criteria())
{
    m_delay.setSingleShot(true);
    m_delay.setInterval(kDelayMs);
    connect(&m_delay, &QTimer::timeout, this, &SmartAlbumForm::askPreview);
}

QString SmartAlbumForm::album() const
{
    return m_album;
}

SmartAlbumForm::Status SmartAlbumForm::status() const
{
    return m_status;
}

PhotoLibrary::Problem SmartAlbumForm::problem() const
{
    return m_problem;
}

bool SmartAlbumForm::lacksSomething() const
{
    return m_criteria.lacks_something;
}

bool SmartAlbumForm::hasUnknown() const
{
    return m_criteria.has_unknown;
}

QStringList SmartAlbumForm::unreadable() const
{
    QStringList names;
    for (const Criterion criterion : m_criteria.unreadable)
        names.append(nameOf(criterion));
    return names;
}

QVariantMap SmartAlbumForm::chosen() const
{
    QVariantMap chosen;
    for (const auto &[name, list] : lists())
        chosen.insert(name, toStrings(m_criteria.*list));
    return chosen;
}

QVariantMap SmartAlbumForm::summaries() const
{
    QVariantMap summaries;
    for (const auto &[name, list] : lists()) {
        const QList<Choice> choices = choicesOf(name);
        QStringList labels;
        for (const QString &id : toStrings(m_criteria.*list)) {
            const auto choice = std::ranges::find(choices, id, &Choice::id);
            labels.append(choice != choices.end() ? choice->label : tr("Unknown"));
        }
        const bool allCount = (list == &AlbumCriteria::people && !m_criteria.any_person)
            || (list == &AlbumCriteria::keywords && m_criteria.all_keywords)
            || list == &AlbumCriteria::without_people || list == &AlbumCriteria::without_places;
        summaries.insert(name, allCount ? QLocale().createSeparatedList(labels) : anyOf(labels));
    }
    return summaries;
}

bool SmartAlbumForm::anyPerson() const
{
    return m_criteria.any_person;
}

void SmartAlbumForm::setAnyPerson(bool any)
{
    change(m_criteria.any_person, any);
}

SmartAlbumForm::Scope SmartAlbumForm::scope() const
{
    switch (m_criteria.scope) {
    case RuleScope::Personal:
        return Scope::Personal;
    case RuleScope::Shared:
        return Scope::Shared;
    case RuleScope::All:
        break;
    }
    return Scope::All;
}

void SmartAlbumForm::setScope(Scope scope)
{
    change(m_criteria.scope, scope == Scope::Personal ? RuleScope::Personal
                             : scope == Scope::Shared ? RuleScope::Shared
                                                      : RuleScope::All);
}

SmartAlbumForm::Kind SmartAlbumForm::kind() const
{
    switch (m_criteria.kind) {
    case RuleKind::Photos:
        return Kind::Photos;
    case RuleKind::Videos:
        return Kind::Videos;
    case RuleKind::Any:
        break;
    }
    return Kind::Any;
}

void SmartAlbumForm::setKind(Kind kind)
{
    change(m_criteria.kind, kind == Kind::Photos ? RuleKind::Photos : kind == Kind::Videos ? RuleKind::Videos : RuleKind::Any);
}

QString SmartAlbumForm::collection() const
{
    return toQString(m_criteria.collection);
}

void SmartAlbumForm::setCollection(const QString &id)
{
    change(m_criteria.collection, rust::String(id.toStdString()));
}

int SmartAlbumForm::stars() const
{
    return m_criteria.stars;
}

void SmartAlbumForm::setStars(int stars)
{
    if (m_criteria.stars == stars)
        return;
    m_criteria.stars = std::uint8_t(stars);
    m_criteria.unrated = false;
    edited();
}

bool SmartAlbumForm::unrated() const
{
    return m_criteria.unrated;
}

void SmartAlbumForm::setUnrated(bool unrated)
{
    if (m_criteria.unrated == unrated)
        return;
    m_criteria.stars = 0;
    m_criteria.unrated = unrated;
    edited();
}

bool SmartAlbumForm::allKeywords() const
{
    return m_criteria.all_keywords;
}

void SmartAlbumForm::setAllKeywords(bool all)
{
    change(m_criteria.all_keywords, all);
}

bool SmartAlbumForm::favourites() const
{
    return m_criteria.favourites;
}

void SmartAlbumForm::setFavourites(bool favourites)
{
    change(m_criteria.favourites, favourites);
}

SmartAlbumForm::Time SmartAlbumForm::time() const
{
    switch (m_criteria.time) {
    case RuleTime::Year:
        return Time::Year;
    case RuleTime::Dates:
        return Time::Dates;
    case RuleTime::Last:
        return Time::Last;
    case RuleTime::Any:
        break;
    }
    return Time::Any;
}

void SmartAlbumForm::setTime(Time time)
{
    change(m_criteria.time, time == Time::Year    ? RuleTime::Year
                            : time == Time::Dates ? RuleTime::Dates
                            : time == Time::Last  ? RuleTime::Last
                                                  : RuleTime::Any);
}

int SmartAlbumForm::year() const
{
    return m_criteria.year;
}

void SmartAlbumForm::setYear(int year)
{
    change(m_criteria.year, std::int32_t(year));
}

QString SmartAlbumForm::firstDay() const
{
    return toIso(m_criteria.has_first_day, m_criteria.first_day);
}

void SmartAlbumForm::setFirstDay(const QString &day)
{
    const QDate date = QDate::fromString(day, Qt::ISODate);
    m_criteria.has_first_day = date.isValid();
    m_criteria.first_day = date.isValid() ? std::int32_t(date.toJulianDay()) : 0;
    edited();
}

QString SmartAlbumForm::lastDay() const
{
    return toIso(m_criteria.has_last_day, m_criteria.last_day);
}

void SmartAlbumForm::setLastDay(const QString &day)
{
    const QDate date = QDate::fromString(day, Qt::ISODate);
    m_criteria.has_last_day = date.isValid();
    m_criteria.last_day = date.isValid() ? std::int32_t(date.toJulianDay()) : 0;
    edited();
}

QString SmartAlbumForm::firstDayText() const
{
    return toText(m_criteria.has_first_day, m_criteria.first_day);
}

QString SmartAlbumForm::lastDayText() const
{
    return toText(m_criteria.has_last_day, m_criteria.last_day);
}

int SmartAlbumForm::count() const
{
    return int(m_criteria.count);
}

void SmartAlbumForm::setCount(int count)
{
    change(m_criteria.count, std::uint32_t(std::max(count, 1)));
}

bool SmartAlbumForm::inMonths() const
{
    return m_criteria.in_months;
}

void SmartAlbumForm::setInMonths(bool inMonths)
{
    change(m_criteria.in_months, inMonths);
}

SmartAlbumForm::TimeProblem SmartAlbumForm::timeProblem() const
{
    if (m_criteria.time != RuleTime::Dates)
        return TimeProblem::None;
    if (!m_criteria.has_first_day && !m_criteria.has_last_day)
        return TimeProblem::NoDay;
    if (m_criteria.has_first_day && m_criteria.has_last_day && m_criteria.first_day > m_criteria.last_day)
        return TimeProblem::Order;
    return TimeProblem::None;
}

bool SmartAlbumForm::complete() const
{
    return m_status == Status::Ready && timeProblem() == TimeProblem::None && elea::bridge::criteria_are_set(m_criteria);
}

SmartAlbumForm::Preview SmartAlbumForm::preview() const
{
    return m_preview;
}

PhotoLibrary::Problem SmartAlbumForm::previewProblem() const
{
    return m_previewProblem;
}

int SmartAlbumForm::matches() const
{
    return m_matches;
}

QVariantList SmartAlbumForm::newest() const
{
    return m_newest;
}

bool SmartAlbumForm::busy() const
{
    return m_busy;
}

template <typename Value>
void SmartAlbumForm::change(Value &field, Value value)
{
    if (field == value)
        return;
    field = value;
    edited();
}

void SmartAlbumForm::edited()
{
    // An answer on its way is to what was there before.
    ++m_previews;
    const bool isComplete = complete();
    if (isComplete) {
        m_delay.start();
    } else {
        m_delay.stop();
        m_matches = -1;
        m_newest.clear();
    }
    m_preview = isComplete ? Preview::Asking : Preview::Incomplete;
    emit changed();
    emit previewChanged();
}

void SmartAlbumForm::load(const QString &album)
{
    m_album = album;
    m_criteria = elea::bridge::new_criteria();
    m_choices.clear();
    m_status = m_library ? Status::Asking : Status::None;
    m_problem = PhotoLibrary::Problem::None;
    edited();
    if (!m_library)
        return;
    struct Answer {
        elea::bridge::CriteriaResult criteria;
        std::optional<elea::bridge::RuleChoices> choices;
    };
    askLibrary(
        m_library.data(), this,
        [album = album.toUtf8()](const elea::bridge::Library &library) {
            Answer answer{album.isEmpty() ? elea::bridge::CriteriaResult{elea::bridge::ErrorKind::None, {}, elea::bridge::new_criteria()}
                                          : library.album_criteria(toRust(album)),
                          std::nullopt};
            if (answer.criteria.error == elea::bridge::ErrorKind::None && !answer.criteria.criteria.newer)
                answer.choices = library.rule_choices(answer.criteria.criteria, namesInGerman());
            return answer;
        },
        [load = ++m_loads](SmartAlbumForm *self, const Answer &answer) {
            if (self->m_loads != load)
                return;
            if (answer.choices)
                self->setChoices(*answer.choices);
            if (!answer.choices || answer.choices->error == elea::bridge::ErrorKind::None)
                self->setCriteria(answer.criteria);
        });
}

void SmartAlbumForm::setCriteria(const elea::bridge::CriteriaResult &result)
{
    m_criteria = result.criteria;
    if (m_criteria.time != RuleTime::Year)
        m_criteria.year = QDate::currentDate().year();
    if (m_criteria.time != RuleTime::Last)
        m_criteria.count = kUsualMonths;
    m_problem = toProblem(result.error);
    m_status = m_problem != PhotoLibrary::Problem::None ? Status::Failed : m_criteria.newer ? Status::Newer : Status::Ready;
    edited();
}

void SmartAlbumForm::setChoices(const elea::bridge::RuleChoices &choices)
{
    if (choices.error != elea::bridge::ErrorKind::None) {
        m_problem = toProblem(choices.error);
        m_status = Status::Failed;
        emit changed();
        return;
    }
    QList<Choice> people;
    for (const auto &person : choices.people) {
        const QString name = toQString(person.name);
        people.append({toQString(person.id), name.isEmpty() ? tr("Unnamed") : name,
                       tr("%Ln photo(s)", nullptr, int(person.count)), toQString(person.cover), {}});
    }
    QCollator collator;
    // Without a language set, upper case would come before all lower case.
    collator.setCaseSensitivity(Qt::CaseInsensitive);
    std::ranges::stable_sort(people, [&collator](const Choice &one, const Choice &other) {
        return collator.compare(one.label, other.label) < 0;
    });
    QList<Choice> places;
    for (const auto &place : choices.places) {
        places.append({toQString(place.id),
                       placeLabel(toQString(place.city), toQString(place.region), toQString(place.country_code)),
                       {}, {}, toStrings(place.names)});
    }
    QList<Choice> cameras;
    for (const auto &camera : choices.cameras)
        cameras.append({toQString(camera.id), cameraName(toQString(camera.make), toQString(camera.model)), {}, {}, {}});
    QList<Choice> users;
    for (const QVariant &user : toChoices(choices.users)) {
        const QVariantMap entry = user.toMap();
        users.append({entry[u"value"_s].toString(), entry[u"label"_s].toString(), {}, {}, {}});
    }
    QList<Choice> keywords;
    for (const QString &keyword : toStrings(choices.keywords))
        keywords.append({keyword, keyword, {}, {}, {}});
    m_choices = {{u"people"_s, people},   {u"withoutPeople"_s, people}, {u"places"_s, places},
                 {u"withoutPlaces"_s, places}, {u"cameras"_s, cameras}, {u"contributors"_s, users},
                 {u"keywords"_s, keywords}};
    emit changed();
}

QList<SmartAlbumForm::Choice> SmartAlbumForm::choicesOf(const QString &list) const
{
    if (list != u"albums"_s)
        return m_choices.value(list);
    QList<Choice> albums;
    if (!m_library)
        return albums;
    for (const QVariant &entry : m_library->albums()) {
        const QVariantMap album = entry.toMap();
        // An album that fills itself cannot be filled from another such one.
        if (!album[u"smart"_s].toBool()) {
            albums.append({album[u"id"_s].toString(), album[u"name"_s].toString(),
                           tr("%Ln item(s)", nullptr, album[u"count"_s].toInt()), {}, {}});
        }
    }
    return albums;
}

QVariantList SmartAlbumForm::offered(const QString &list, const QString &text) const
{
    QList<Choice> choices = choicesOf(list);
    // One that is no longer there to choose can still be taken out.
    for (const QString &id : chosen().value(list).toStringList()) {
        if (std::ranges::find(choices, id, &Choice::id) == choices.end())
            choices.append({id, tr("Unknown"), {}, {}, {}});
    }
    const QString wanted = People::fold(text);
    QVariantList offered;
    for (const Choice &choice : std::as_const(choices)) {
        const auto matches = [&wanted](const QString &name) { return People::fold(name).contains(wanted); };
        if (matches(choice.label) || std::ranges::any_of(choice.names, matches)) {
            offered.append(QVariantMap{{u"value"_s, choice.id},
                                       {u"label"_s, choice.label},
                                       {u"detail"_s, choice.detail},
                                       {u"face"_s, choice.face}});
        }
    }
    return offered;
}

void SmartAlbumForm::choose(const QString &list, const QStringList &ids)
{
    const auto entry = std::ranges::find(lists(), list, &std::pair<QString, rust::Vec<rust::String> AlbumCriteria::*>::first);
    if (entry == lists().end() || toStrings(m_criteria.*entry->second) == ids)
        return;
    rust::Vec<rust::String> chosen;
    for (const QString &id : ids)
        chosen.push_back(rust::String(id.toStdString()));
    m_criteria.*entry->second = std::move(chosen);
    edited();
}

void SmartAlbumForm::askPreview()
{
    if (!m_library || !complete())
        return;
    m_preview = Preview::Asking;
    emit previewChanged();
    askLibrary(
        m_library.data(), this,
        [criteria = m_criteria](const elea::bridge::Library &library) { return library.preview_criteria(criteria); },
        [preview = ++m_previews](SmartAlbumForm *self, const elea::bridge::CriteriaPreview &answer) {
            if (self->m_previews == preview)
                self->setPreview(answer);
        });
}

void SmartAlbumForm::setPreview(const elea::bridge::CriteriaPreview &preview)
{
    m_previewProblem = toProblem(preview.error);
    m_preview = m_previewProblem == PhotoLibrary::Problem::None ? Preview::Ready : Preview::Failed;
    m_matches = m_preview == Preview::Ready ? int(preview.count) : -1;
    m_newest.clear();
    for (const auto key : preview.newest)
        m_newest.append(qint64(key));
    emit previewChanged();
}

void SmartAlbumForm::save(const QString &name, bool acceptsFuturePhotos)
{
    if (!m_library || m_busy || !complete())
        return;
    m_busy = true;
    emit busyChanged();
    askLibrary(
        m_library.data(), this,
        [criteria = m_criteria, album = m_album.toUtf8(), name = name.toUtf8(),
         acceptsFuturePhotos](const elea::bridge::Library &library) {
            if (album.isEmpty())
                return library.create_smart_album(toRust(name), criteria);
            const auto outcome = library.set_album_criteria(toRust(album), criteria, acceptsFuturePhotos);
            return elea::bridge::AlbumCreated{outcome.error, outcome.message, rust::String(album.toStdString())};
        },
        [](SmartAlbumForm *self, const elea::bridge::AlbumCreated &answer) {
            self->m_busy = false;
            emit self->busyChanged();
            const PhotoLibrary::Problem problem = toProblem(answer.error);
            if (problem == PhotoLibrary::Problem::None)
                emit self->saved(toQString(answer.id));
            else if (problem == PhotoLibrary::Problem::FuturePhotosNotAccepted)
                emit self->acceptanceNeeded();
            else
                emit self->failed(problem, toQString(answer.message));
        });
}
