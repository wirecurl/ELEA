#include "trimhistory.h"

#include "datetexts.h"
#include "librarycall.h"

#include <algorithm>

using namespace Qt::StringLiterals;

namespace {

using elea::bridge::TrimStep;
using elea::bridge::TrimVersion;

QString titleOf(const TrimVersion &version)
{
    const QString range = version.end_ms == 0
        ? QString()
        : TrimHistory::tr("Trimmed to %1 – %2").arg(placeText(qint64(version.start_ms)), placeText(qint64(version.end_ms)));
    QString step;
    switch (version.step) {
    case TrimStep::Trimmed:
        return range;
    case TrimStep::Reset:
        step = TrimHistory::tr("Reset");
        break;
    case TrimStep::Undone:
        step = TrimHistory::tr("Undone");
        break;
    case TrimStep::TakenOver:
        step = TrimHistory::tr("Taken over from a merged duplicate");
        break;
    }
    return range.isEmpty() ? step : step + u": "_s + range;
}

} // namespace

int TrimHistory::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_rows.size());
}

QVariant TrimHistory::data(const QModelIndex &index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid))
        return {};
    const Row &row = m_rows[size_t(index.row())];
    switch (role) {
    case TitleRole:
        return row.title;
    case DetailRole:
        return row.detail;
    case SavedRole:
    case UsableRole:
        return true;
    case PictureRole:
        return QImage();
    case CurrentRole:
        return index.row() == m_current;
    case StepRole:
    case OpenRole:
    case KeepableRole:
        return false;
    case KeptAsRole:
        return QString();
    case StepsRole:
        return 0;
    default:
        return {};
    }
}

void TrimHistory::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    if (m_library)
        m_library->disconnect(this);
    m_library = library;
    if (m_library)
        connect(m_library, &PhotoLibrary::refreshingChanged, this, &TrimHistory::retry);
    emit libraryChanged();
    reopen();
}

void TrimHistory::setDraft(TrimDraft *draft)
{
    if (m_draft == draft)
        return;
    if (m_draft)
        m_draft->disconnect(this);
    m_draft = draft;
    if (m_draft) {
        connect(m_draft, &TrimDraft::opened, this, &TrimHistory::reopen);
        connect(m_draft, &TrimDraft::changed, this, &TrimHistory::mark);
    }
    emit draftChanged();
    reopen();
}

void TrimHistory::setActive(bool active)
{
    if (m_active == active)
        return;
    m_active = active;
    emit activeChanged();
    if (m_active && !m_known)
        load();
}

// Another video, or none.
void TrimHistory::reopen()
{
    ++m_generation;
    m_loading = false;
    m_known = false;
    m_problem = PhotoLibrary::Problem::None;
    beginResetModel();
    m_rows.clear();
    m_current = -1;
    endResetModel();
    emit loaded();
    if (m_active)
        load();
}

void TrimHistory::load()
{
    if (m_loading || !m_library || !m_draft || m_draft->whole() == 0)
        return;
    m_loading = true;
    m_problem = PhotoLibrary::Problem::None;
    emit loaded();
    askLibrary(
        m_library, this, [key = m_draft->key()](const elea::bridge::Library &library) { return library.trim_history(key); },
        [generation = m_generation](TrimHistory *history, const elea::bridge::TrimHistory &answer) {
            if (history->m_generation == generation)
                history->setResult(answer);
        });
}

// The server may be back.
void TrimHistory::retry()
{
    if (m_active && m_problem != PhotoLibrary::Problem::None && !m_library->refreshing()
        && m_library->problem() == PhotoLibrary::Problem::None)
        load();
}

void TrimHistory::setResult(const elea::bridge::TrimHistory &history)
{
    m_loading = false;
    m_problem = toProblem(history.error);
    m_known = m_problem == PhotoLibrary::Problem::None;
    beginResetModel();
    m_rows.clear();
    if (m_known) {
        const qint64 whole = m_draft->whole();
        for (const TrimVersion &version : history.versions) {
            const bool isWhole = version.end_ms == 0;
            m_rows.push_back({.title = titleOf(version),
                              .detail = detailOf(toQString(version.author), version.created_at, version.is_undone),
                              .start = isWhole ? 0 : qint64(version.start_ms),
                              .end = isWhole ? whole : qint64(version.end_ms)});
        }
        std::ranges::reverse(m_rows);
        m_rows.push_back({.title = tr("Original"), .detail = {}, .start = 0, .end = whole});
    }
    m_current = -1;
    endResetModel();
    emit loaded();
    mark();
}

void TrimHistory::mark()
{
    const auto shown = std::ranges::find_if(m_rows, [this](const Row &row) {
        return row.start == m_draft->start() && row.end == m_draft->end();
    });
    const int current = shown == m_rows.end() ? -1 : int(shown - m_rows.begin());
    if (current == m_current)
        return;
    m_current = current;
    emit dataChanged(index(0), index(int(m_rows.size()) - 1), {CurrentRole});
}

void TrimHistory::choose(int row)
{
    if (!m_draft || row < 0 || row >= rowCount())
        return;
    const Row &chosen = m_rows[size_t(row)];
    m_draft->choose(chosen.start, chosen.end);
}
