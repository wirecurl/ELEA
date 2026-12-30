#include "guestdesk.h"

#include "librarycall.h"

#include <QLocale>

#include <array>
#include <utility>

namespace {

rust::Vec<rust::String> toStrings(const QStringList &texts)
{
    rust::Vec<rust::String> strings;
    strings.reserve(size_t(texts.size()));
    for (const QString &text : texts)
        strings.push_back(rust::String(text.toStdString()));
    return strings;
}

} // namespace

GuestDesk::GuestDesk(QObject *parent)
    : QObject(parent)
{
}

PhotoLibrary *GuestDesk::library() const
{
    return m_library;
}

void GuestDesk::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    if (m_library)
        disconnect(m_library, nullptr, this, nullptr);
    m_library = library;
    if (m_library)
        connect(m_library, &PhotoLibrary::guestsChanged, this, &GuestDesk::follow);
    emit libraryChanged();
    follow();
}

bool GuestDesk::enabled() const
{
    return !m_known || m_enabled;
}

int GuestDesk::waiting() const
{
    return m_waiting;
}

int GuestDesk::refused() const
{
    return m_refused;
}

bool GuestDesk::offered() const
{
    return m_known && (m_enabled || m_waiting > 0 || m_refused > 0);
}

bool GuestDesk::busy() const
{
    return !m_orders.empty();
}

void GuestDesk::follow()
{
    if (m_library)
        setSummary(m_library->bridge().guest_summary());
    else
        setSummary({});
}

void GuestDesk::setSummary(const elea::bridge::GuestSummary &summary)
{
    const int waiting = int(summary.waiting);
    const int refused = int(summary.refused);
    if (summary.is_known == m_known && summary.enabled == m_enabled && waiting == m_waiting && refused == m_refused)
        return;
    m_known = summary.is_known;
    m_enabled = summary.enabled;
    m_waiting = waiting;
    m_refused = refused;
    emit changed();
}

void GuestDesk::decide(Decision decision, GuestFiles *files, const QList<qint64> &keys)
{
    if (busy() || !files)
        return;
    const QList<qint64> chosen = decision == Decision::Accept ? files->acceptable(keys) : keys;
    send({decision, files->idsOf(chosen), QLocale().createSeparatedList(files->albumsOf(chosen)), true});
}

void GuestDesk::undoRefusal(const QStringList &ids)
{
    send({Decision::Restore, ids, {}, false});
}

void GuestDesk::send(Order order)
{
    if (!m_library || order.ids.isEmpty())
        return;
    m_orders.push_back(std::move(order));
    if (m_orders.size() > 1)
        return;
    emit busyChanged();
    take(m_orders.front());
}

void GuestDesk::take(const Order &order)
{
    using elea::bridge::GuestDecision;
    static constexpr std::array kDecisions{GuestDecision::Accept, GuestDecision::Refuse, GuestDecision::Restore,
                                           GuestDecision::Delete};
    askLibrary(m_library.data(), this,
               [decision = kDecisions[size_t(order.decision)], ids = order.ids](const elea::bridge::Library &library) {
                   const auto strings = toStrings(ids);
                   return library.decide_guest_files({strings.data(), strings.size()}, decision);
               },
               [order](GuestDesk *self, const elea::bridge::Outcome &outcome) { self->finish(order, outcome); });
}

void GuestDesk::finish(const Order &order, const elea::bridge::Outcome &outcome)
{
    m_orders.pop_front();
    if (m_orders.empty())
        emit busyChanged();
    else
        take(m_orders.front());
    if (outcome.error != elea::bridge::ErrorKind::None) {
        const bool refused = order.decision == Decision::Restore || order.decision == Decision::Delete;
        const bool known = m_library && m_library->bridge().guest_files(refused).is_current;
        emit failed(toProblem(outcome.error), toQString(outcome.message), known);
    } else if (order.told) {
        emit done(order.decision, order.ids, order.albums);
    }
}
