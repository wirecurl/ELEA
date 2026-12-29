#include "trimdraft.h"

#include "datetexts.h"

#include <QLocale>

#include <algorithm>

namespace {

// The least the server leaves of a video.
constexpr qint64 kLeast = 1000;
// A longer pause makes another step of what is moved next.
constexpr qint64 kPause = 1000;

} // namespace

qint64 TrimDraft::least() const
{
    return std::min(kLeast, m_whole);
}

VideoExtent TrimDraft::extent() const
{
    return VideoExtent({std::uint64_t(start()), std::uint64_t(end()), {}, true});
}

qint64 TrimDraft::delay() const
{
    return isUnsaved() ? 0 : m_delay;
}

void TrimDraft::open(qint64 key)
{
    elea::bridge::Trimming trimming{};
    try {
        trimming = m_library->bridge().trimming(key);
    } catch (const rust::Error &) {
        // The video went away meanwhile; without a length it cannot be trimmed.
    }
    setTrimming(key, trimming);
}

void TrimDraft::setTrimming(qint64 key, const elea::bridge::Trimming &trimming)
{
    m_key = key;
    m_whole = qint64(trimming.whole_ms);
    const bool isTrimmed = trimming.state != elea::bridge::TrimState::None;
    m_saved = isTrimmed ? Part{qint64(trimming.start_ms), qint64(trimming.end_ms)} : Part{0, m_whole};
    m_delay = noticedDelay(trimming);
    m_steps = {m_saved};
    m_step = 0;
    m_moved = Edge::None;
    emit opened();
    emit changed();
}

void TrimDraft::setStart(qint64 at)
{
    change({std::clamp(at, qint64(0), std::max(qint64(0), end() - least())), end()}, Edge::Start);
}

void TrimDraft::setEnd(qint64 at)
{
    change({start(), std::clamp(at, std::min(start() + least(), m_whole), m_whole)}, Edge::End);
}

void TrimDraft::choose(qint64 start, qint64 end)
{
    change({start, end}, Edge::None);
}

void TrimDraft::showWhole()
{
    change({0, m_whole}, Edge::None);
}

void TrimDraft::change(Part part, Edge edge)
{
    if (part == this->part())
        return;
    const bool goesOn = edge != Edge::None && edge == m_moved && m_step > 0 && m_since.elapsed() < kPause;
    m_steps.resize(m_step + 1);
    if (goesOn)
        m_steps.back() = part;
    else
        m_steps.push_back(part);
    m_step = m_steps.size() - 1;
    m_moved = edge;
    m_since.start();
    emit changed();
}

void TrimDraft::undo()
{
    if (canUndo())
        goTo(m_step - 1);
}

void TrimDraft::redo()
{
    if (canRedo())
        goTo(m_step + 1);
}

void TrimDraft::goTo(std::size_t step)
{
    m_step = step;
    m_moved = Edge::None;
    emit changed();
}

QString TrimDraft::placeText(qint64 ms)
{
    return ::placeText(ms);
}

QString TrimDraft::delayText(qint64 delay)
{
    return tr("Downloaded, the video begins %1 s later than chosen.").arg(QLocale().toString(double(delay) / 1000, 'f', 1));
}

QVariant TrimDraft::save()
{
    return m_library->trim(m_key, start(), end());
}
