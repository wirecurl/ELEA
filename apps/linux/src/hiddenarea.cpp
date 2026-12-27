#include "hiddenarea.h"

#include "librarycall.h"

#include <array>
#include <chrono>

using namespace Qt::StringLiterals;
using namespace std::chrono_literals;

namespace {

// As long as the server keeps it open without being asked for anything.
constexpr auto kIdle = 5min;
// How often at most the server hears that somebody is there.
constexpr auto kKeepOpen = 30s;

} // namespace

HiddenArea::HiddenArea(QObject *parent)
    : QObject(parent)
    , m_watch(kIdle, kKeepOpen)
{
    connect(&m_watch, &IdleWatch::over, this, &HiddenArea::lock);
    connect(&m_watch, &IdleWatch::touched, this, &HiddenArea::keepOpen);
}

HiddenArea::~HiddenArea()
{
    lock();
}

PhotoLibrary *HiddenArea::library() const
{
    return m_library;
}

void HiddenArea::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    if (m_library)
        disconnect(m_library, nullptr, this, nullptr);
    m_library = library;
    if (m_library)
        connect(m_library, &PhotoLibrary::hiddenChanged, this, &HiddenArea::follow);
    emit libraryChanged();
    follow();
}

bool HiddenArea::isOpen() const
{
    return m_open;
}

bool HiddenArea::busy() const
{
    return m_busy;
}

PhotoLibrary::Problem HiddenArea::problem() const
{
    return m_problem;
}

void HiddenArea::follow()
{
    const bool open = m_library && m_library->bridge().is_hidden_open();
    if (open == m_open)
        return;
    m_open = open;
    if (open)
        m_watch.start();
    else
        m_watch.stop();
    emit openChanged();
}

void HiddenArea::unlock(const QString &password)
{
    if (!m_library || m_busy)
        return;
    setBusy(true);
    setProblem(PhotoLibrary::Problem::None);
    askLibrary(m_library.data(), this,
               [password = password.toUtf8()](const elea::bridge::Library &library) { return library.open_hidden(toRust(password)); },
               [](HiddenArea *self, const elea::bridge::Outcome &outcome) {
                   self->setBusy(false);
                   self->setProblem(toProblem(outcome.error));
               });
}

void HiddenArea::lock()
{
    if (m_library)
        m_library->bridge().close_hidden();
}

void HiddenArea::touch()
{
    m_watch.touch();
}

void HiddenArea::keepOpen()
{
    if (!m_library)
        return;
    // That the server has closed it comes with hiddenChanged().
    askLibrary(m_library.data(), this, [](const elea::bridge::Library &library) { return library.keep_hidden_open(); },
               [](HiddenArea *, const elea::bridge::Outcome &) {});
}

void HiddenArea::forgetProblem()
{
    setProblem(PhotoLibrary::Problem::None);
}

void HiddenArea::change(Action action, const QList<qint64> &keys)
{
    if (!m_library || m_busy || keys.isEmpty())
        return;
    using elea::bridge::HiddenAction;
    static constexpr std::array kActions{HiddenAction::Unhide, HiddenAction::Trash, HiddenAction::Restore, HiddenAction::Delete};
    setBusy(true);
    askLibrary(m_library.data(), this,
               [action = kActions[size_t(action)], keys = toKeys(keys)](const elea::bridge::Library &library) {
                   return library.change_hidden(toRust(keys), action);
               },
               [action, count = int(keys.size())](HiddenArea *self, const elea::bridge::Outcome &outcome) {
                   self->setBusy(false);
                   if (outcome.error == elea::bridge::ErrorKind::None)
                       emit self->changed(action, count);
                   else
                       emit self->failed(toProblem(outcome.error), toQString(outcome.message));
               });
}

void HiddenArea::setBusy(bool busy)
{
    if (busy == m_busy)
        return;
    m_busy = busy;
    emit busyChanged();
}

void HiddenArea::setProblem(PhotoLibrary::Problem problem)
{
    if (problem == m_problem)
        return;
    m_problem = problem;
    emit problemChanged();
}
