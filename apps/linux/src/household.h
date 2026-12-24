#pragma once

#include "photolibrary.h"

#include <QObject>
#include <QPointer>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

#include <functional>
#include <vector>

// People as options to choose from, [{value, label}] by name.
QVariantList toChoices(const rust::Vec<elea::bridge::Person> &people);

// The shared library of the household and the user's part in it. The members show offline; every change needs the
// server and ends in done() or failed().
class Household : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    Q_PROPERTY(bool member READ member NOTIFY changed)
    // Of the shared library; empty for others than members.
    Q_PROPERTY(QString name READ name NOTIFY changed)
    // [{name, isUser}] in the order they joined.
    Q_PROPERTY(QVariantList members READ members NOTIFY changed)
    // [{id, user, invitedBy, createdAt}]: the user's own open invitations, and those of others members see.
    Q_PROPERTY(QVariantList received READ received NOTIFY changed)
    Q_PROPERTY(QVariantList sent READ sent NOTIFY changed)
    // Whether the server said yet which rules there are.
    Q_PROPERTY(bool rulesKnown READ rulesKnown NOTIFY rulesChanged)
    // [{start, cameraOnly}]: what goes into the shared library on its own; start is an ISO date or empty.
    Q_PROPERTY(QVariantList rules READ rules NOTIFY rulesChanged)
    // Whether the server keeps one more.
    Q_PROPERTY(bool canAddRule READ canAddRule NOTIFY rulesChanged)
    // [{value, label}]: the users the last loadPeople() found to invite.
    Q_PROPERTY(QVariantList people READ people NOTIFY peopleChanged)
    Q_PROPERTY(Loading peopleLoading READ peopleLoading NOTIFY peopleChanged)
    // Why the people could not be loaded; meaningful when that failed.
    Q_PROPERTY(PhotoLibrary::Problem peopleProblem READ peopleProblem NOTIFY peopleChanged)
    // A change is on its way; others wait for it.
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)

public:
    enum class Change { Create, Rename, Invite, Join, Decline, Leave, Dissolve, SetRules };
    Q_ENUM(Change)
    enum class Loading { No, Running, Done, Failed };
    Q_ENUM(Loading)
    // The most rules the server keeps.
    static constexpr int maxRules = 16;

    explicit Household(QObject *parent = nullptr);

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    bool member() const;
    QString name() const;
    QVariantList members() const;
    QVariantList received() const;
    QVariantList sent() const;
    bool rulesKnown() const;
    QVariantList rules() const;
    bool canAddRule() const;
    QVariantList people() const;
    Loading peopleLoading() const;
    PhotoLibrary::Problem peopleProblem() const;
    bool busy() const;

    Q_INVOKABLE void create(const QString &name);
    Q_INVOKABLE void rename(const QString &name);
    // Asks the server whom to invite.
    Q_INVOKABLE void loadPeople();
    Q_INVOKABLE void invite(const QString &id, const QString &name);
    Q_INVOKABLE void join(const QString &invitation);
    Q_INVOKABLE void decline(const QString &invitation);
    // With a copy of everything or of what the user added; the last member dissolves the library and keeps it all.
    Q_INVOKABLE void leave(bool keepEverything);
    // The rule at index, or a new one at the end; start is an ISO date or empty.
    Q_INVOKABLE void setRule(int index, const QString &start, bool cameraOnly);
    Q_INVOKABLE void removeRule(int index);

    // What the library answered.
    void setHousehold(const elea::bridge::Household &household);
    void setPeople(const elea::bridge::PeopleResult &result);

signals:
    void libraryChanged();
    void changed();
    void rulesChanged();
    void peopleChanged();
    void busyChanged();
    // subject names the shared library or the person a change is about; empty for the rest.
    void done(Household::Change change, const QString &subject);
    void failed(PhotoLibrary::Problem problem, const QString &details);

private:
    void read();
    void start(Change change, const QString &subject,
               std::function<elea::bridge::Outcome(const elea::bridge::Library &)> call);
    void saveRules(std::vector<elea::bridge::SharingRule> rules);

    QPointer<PhotoLibrary> m_library;
    bool m_member = false;
    QString m_name;
    QVariantList m_members;
    QVariantList m_received;
    QVariantList m_sent;
    bool m_rulesKnown = false;
    std::vector<elea::bridge::SharingRule> m_rules;
    QVariantList m_shownRules;
    QVariantList m_people;
    Loading m_peopleLoading = Loading::No;
    PhotoLibrary::Problem m_peopleProblem = PhotoLibrary::Problem::None;
    bool m_busy = false;
};
