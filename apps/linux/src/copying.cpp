#include "copying.h"

#include <QFileInfo>

#include <chrono>
#include <utility>

using namespace Qt::StringLiterals;

Copying::Copying(QObject *parent)
    : QObject(parent)
{
    m_look.setInterval(std::chrono::milliseconds(200));
    connect(&m_look, &QTimer::timeout, this, [this] {
        if (m_control)
            setProgress((*m_control)->progress());
    });
}

Copying::~Copying()
{
    if (m_control)
        (*m_control)->stop();
    forget();
}

Copying::Status Copying::status() const
{
    return m_status;
}

PhotoLibrary::Problem Copying::problem() const
{
    return m_problem;
}

QString Copying::suggestedName() const
{
    return m_order ? toQString((*m_order)->file_name()) : QString();
}

int Copying::saved() const
{
    return int(m_files.size());
}

int Copying::missing() const
{
    return m_missing;
}

QString Copying::fileName() const
{
    return m_files.isEmpty() ? QString() : QFileInfo(m_files.constFirst()).fileName();
}

QUrl Copying::folder() const
{
    return m_files.isEmpty() ? QUrl() : QUrl::fromLocalFile(QFileInfo(m_files.constLast()).absolutePath());
}

int Copying::total() const
{
    return int(m_progress.total);
}

int Copying::made() const
{
    return int(m_progress.made);
}

int Copying::fetched() const
{
    return int(m_progress.fetched);
}

qreal Copying::arrived() const
{
    return m_progress.total == 0 ? 0 : qMin(1.0, (m_progress.fetched + m_progress.part) / m_progress.total);
}

QVariantMap Copying::last() const
{
    if (!m_library)
        return {};
    const elea::bridge::CopyWish last = m_library->bridge().last_copies();
    return {{u"longestSide"_s, last.longest_side}, {u"text"_s, toQString(last.text)}};
}

void Copying::order(const QList<qint64> &keys, int longestSide, bool keepPlace, const QString &text,
                    const PhotoVersions *versions)
{
    if (m_status == Status::Ordering || m_status == Status::Saving || !m_library || longestSide < 0)
        return;
    forget();
    m_files.clear();
    m_missing = 0;
    setProgress({});
    setStatus(Status::Ordering);
    const elea::bridge::CopyWish wish{std::uint32_t(longestSide), keepPlace, rust::String(text.toStdString())};
    auto states = elea::bridge::new_copied_versions();
    if (versions) {
        for (const auto &state : versions->toCopy())
            states->add(**state);
    }
    m_control = m_library->orderCopies(
        keys, wish, std::move(states),
        // The library outlives its workers; this object may not.
        [self = QPointer<Copying>(this), library = m_library.get(),
         generation = ++m_generation](const PhotoLibrary::CopyOrder &order) {
            if (!self || self->m_generation != generation) {
                library->forgetCopies(order);
                return;
            }
            const PhotoLibrary::Problem problem = toProblem((*order)->error());
            if (problem == PhotoLibrary::Problem::None)
                self->m_order = order;
            self->setStatus(self->m_order ? Status::Ordered : Status::None, problem);
        });
}

void Copying::save(const QUrl &target)
{
    if ((m_status != Status::Ordered && m_status != Status::Done) || !m_library || !m_order || !target.isLocalFile())
        return;
    m_target = target;
    setProgress({});
    setStatus(Status::Saving);
    m_look.start();
    const bool isFolder = suggestedName().isEmpty();
    m_control = m_library->saveCopies(
        m_order, target.toLocalFile(), isFolder,
        [self = QPointer<Copying>(this), generation = m_generation](const elea::bridge::SavedCopies &saved) {
            if (self && self->m_generation == generation)
                self->setSaved(saved);
        });
}

void Copying::saveAgain()
{
    save(m_target);
}

void Copying::cancel()
{
    if (m_control)
        (*m_control)->stop();
    // How many are there is known once it has ended.
    if (m_status == Status::Saving)
        return;
    ++m_generation;
    forget();
    setStatus(Status::None);
}

void Copying::setProgress(const elea::bridge::CopyingProgress &progress)
{
    m_progress = progress;
    emit progressed();
}

void Copying::setSaved(const elea::bridge::SavedCopies &saved)
{
    m_files = toStrings(saved.files);
    m_missing = int(saved.missing);
    const PhotoLibrary::Problem problem = toProblem(saved.error);
    if (problem == PhotoLibrary::Problem::Cancelled && m_files.isEmpty())
        setStatus(Status::None);
    else
        setStatus(Status::Done, problem);
}

void Copying::setStatus(Status status, PhotoLibrary::Problem problem)
{
    m_status = status;
    m_problem = problem;
    if (status != Status::Ordering && status != Status::Saving) {
        m_look.stop();
        m_control.reset();
    }
    emit statusChanged();
}

void Copying::forget()
{
    if (m_order && m_library)
        m_library->forgetCopies(m_order);
    m_order.reset();
}
