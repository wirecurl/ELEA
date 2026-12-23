#include "household.h"

#include <QCollator>
#include <QDateTime>
#include <QThreadPool>

#include <algorithm>
#include <memory>

using namespace Qt::StringLiterals;

namespace {

QVariantList toList(const rust::Vec<elea::bridge::Invitation> &invitations)
{
    QVariantList list;
    for (const auto &invitation : invitations) {
        list.append(QVariantMap{{u"id"_s, toQString(invitation.id)},
                                {u"user"_s, toQString(invitation.user)},
                                {u"invitedBy"_s, toQString(invitation.invited_by)},
                                {u"createdAt"_s, QDateTime::fromSecsSinceEpoch(invitation.created_at)}});
    }
    return list;
}

} // namespace

Household::Household(QObject *parent)
    : QObject(parent)
{
}

PhotoLibrary *Household::library() const
{
    return m_library;
}

void Household::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    if (m_library)
        m_library->disconnect(this);
    m_library = library;
    if (library) {
        connect(library, &PhotoLibrary::changed, this, &Household::read);
        connect(library, &PhotoLibrary::sharingChanged, this, &Household::read);
    }
    emit libraryChanged();
    read();
}

bool Household::member() const
{
    return m_member;
}

QString Household::name() const
{
    return m_name;
}

QVariantList Household::members() const
{
    return m_members;
}

QVariantList Household::received() const
{
    return m_received;
}

QVariantList Household::sent() const
{
    return m_sent;
}

bool Household::rulesKnown() const
{
    return m_rulesKnown;
}

QVariantList Household::rules() const
{
    return m_shownRules;
}

bool Household::canAddRule() const
{
    return m_rulesKnown && m_rules.size() < size_t(maxRules);
}

QVariantList Household::people() const
{
    return m_people;
}

Household::Loading Household::peopleLoading() const
{
    return m_peopleLoading;
}

PhotoLibrary::Problem Household::peopleProblem() const
{
    return m_peopleProblem;
}

bool Household::busy() const
{
    return m_busy;
}

void Household::create(const QString &name)
{
    const QString trimmed = name.trimmed();
    start(Change::Create, trimmed, [name = trimmed.toUtf8()](const elea::bridge::Library &library) {
        return library.create_shared_library(toRust(name));
    });
}

void Household::rename(const QString &name)
{
    const QString trimmed = name.trimmed();
    start(Change::Rename, trimmed, [name = trimmed.toUtf8()](const elea::bridge::Library &library) {
        return library.rename_shared_library(toRust(name));
    });
}

void Household::loadPeople()
{
    if (!m_library || m_peopleLoading == Loading::Running)
        return;
    m_peopleLoading = Loading::Running;
    m_people.clear();
    emit peopleChanged();
    const elea::bridge::Library *bridge = &m_library->bridge();
    PhotoLibrary *library = m_library;
    library->workers().start([bridge, library, self = QPointer<Household>(this)] {
        auto result = std::make_shared<elea::bridge::PeopleResult>(bridge->invitable());
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, result] {
                if (self)
                    self->setPeople(*result);
            },
            Qt::QueuedConnection);
    });
}

void Household::invite(const QString &id, const QString &name)
{
    start(Change::Invite, name, [id = id.toUtf8()](const elea::bridge::Library &library) {
        return library.invite(toRust(id));
    });
}

void Household::join(const QString &invitation)
{
    start(Change::Join, {}, [id = invitation.toUtf8()](const elea::bridge::Library &library) {
        return library.answer_invitation(toRust(id), true);
    });
}

void Household::decline(const QString &invitation)
{
    start(Change::Decline, {}, [id = invitation.toUtf8()](const elea::bridge::Library &library) {
        return library.answer_invitation(toRust(id), false);
    });
}

void Household::leave(bool keepEverything)
{
    start(m_members.size() > 1 ? Change::Leave : Change::Dissolve, m_name,
          [keepEverything](const elea::bridge::Library &library) {
              return library.leave_shared_library(keepEverything);
          });
}

void Household::setRule(int index, const QString &start, bool cameraOnly)
{
    const QDate day = QDate::fromString(start, Qt::ISODate);
    const elea::bridge::SharingRule rule{day.isValid(), day.isValid() ? std::int32_t(day.toJulianDay()) : 0, cameraOnly};
    auto rules = m_rules;
    if (index >= 0 && size_t(index) < rules.size())
        rules[size_t(index)] = rule;
    else
        rules.push_back(rule);
    saveRules(std::move(rules));
}

void Household::removeRule(int index)
{
    if (index < 0 || size_t(index) >= m_rules.size())
        return;
    auto rules = m_rules;
    rules.erase(rules.begin() + index);
    saveRules(std::move(rules));
}

QString Household::describe(PhotoLibrary::Problem problem)
{
    // Nothing here is kept for later, unlike a change to the photos.
    if (problem == PhotoLibrary::Problem::Offline)
        return tr("This needs the server, which can’t be reached right now.");
    return PhotoLibrary::describe(problem);
}

void Household::saveRules(std::vector<elea::bridge::SharingRule> rules)
{
    start(Change::SetRules, {}, [rules = std::move(rules)](const elea::bridge::Library &library) {
        return library.set_sharing_rules({rules.data(), rules.size()});
    });
}

void Household::start(Change change, const QString &subject,
                      std::function<elea::bridge::Outcome(const elea::bridge::Library &)> call)
{
    if (!m_library || m_busy)
        return;
    m_busy = true;
    emit busyChanged();
    const elea::bridge::Library *bridge = &m_library->bridge();
    PhotoLibrary *library = m_library;
    library->workers().start([bridge, library, self = QPointer<Household>(this), change, subject, call = std::move(call)] {
        auto outcome = std::make_shared<elea::bridge::Outcome>(call(*bridge));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, change, subject, outcome] {
                if (!self)
                    return;
                self->read();
                self->m_busy = false;
                emit self->busyChanged();
                const PhotoLibrary::Problem problem = toProblem(outcome->error);
                if (problem == PhotoLibrary::Problem::None)
                    emit self->done(change, subject);
                else
                    emit self->failed(problem, toQString(outcome->message));
            },
            Qt::QueuedConnection);
    });
}

void Household::read()
{
    elea::bridge::Household household{};
    if (m_library) {
        try {
            household = m_library->bridge().household();
        } catch (const rust::Error &) {
            // The store is unreadable; there is no shared library to show until the next change.
        }
    }
    setHousehold(household);
}

void Household::setHousehold(const elea::bridge::Household &household)
{
    QVariantList members;
    for (const auto &member : household.members)
        members.append(QVariantMap{{u"name"_s, toQString(member.name)}, {u"isUser"_s, member.is_user}});
    const QString name = toQString(household.name);
    const QVariantList received = toList(household.received);
    const QVariantList sent = toList(household.sent);
    const bool different = household.member != m_member || name != m_name || members != m_members
        || received != m_received || sent != m_sent;
    m_member = household.member;
    m_name = name;
    m_members = members;
    m_received = received;
    m_sent = sent;

    m_rules.assign(household.rules.begin(), household.rules.end());
    QVariantList rules;
    for (const auto &rule : m_rules) {
        const QString start = rule.has_start ? QDate::fromJulianDay(rule.start_day).toString(Qt::ISODate) : QString();
        rules.append(QVariantMap{{u"start"_s, start}, {u"cameraOnly"_s, rule.camera_only}});
    }
    const bool otherRules = household.rules_known != m_rulesKnown || rules != m_shownRules;
    m_rulesKnown = household.rules_known;
    m_shownRules = rules;

    if (different)
        emit changed();
    if (otherRules)
        emit rulesChanged();
}

void Household::setPeople(const elea::bridge::PeopleResult &result)
{
    m_peopleProblem = toProblem(result.error);
    m_peopleLoading = m_peopleProblem == PhotoLibrary::Problem::None ? Loading::Done : Loading::Failed;
    std::vector<std::pair<QString, QString>> people;
    for (const auto &person : result.people)
        people.emplace_back(toQString(person.name), toQString(person.id));
    QCollator collator;
    // Without a language set, upper case would come before all lower case.
    collator.setCaseSensitivity(Qt::CaseInsensitive);
    std::ranges::sort(people, [&collator](const auto &one, const auto &other) {
        return collator.compare(one.first, other.first) < 0;
    });
    m_people.clear();
    for (const auto &[name, id] : people)
        m_people.append(QVariantMap{{u"value"_s, id}, {u"label"_s, name}});
    emit peopleChanged();
}
