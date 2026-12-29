#include "filmstrip.h"

#include <QVideoFrame>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdlib>

namespace {

// In pixels, for a screen of twice the density.
constexpr int kHeight = 112;
// For each of them the player fetches a piece of the video.
constexpr int kMost = 24;
constexpr std::chrono::seconds kPatience(10);

} // namespace

FilmStrip::FilmStrip(QObject *parent)
    : QAbstractListModel(parent)
{
    m_patience.setSingleShot(true);
    m_patience.setInterval(kPatience);
    // Does without the picture that does not come.
    connect(&m_patience, &QTimer::timeout, this, [this] { goTo(m_next + 1); });
    connect(&m_sink, &QVideoSink::videoFrameChanged, this, &FilmStrip::take);
    connect(&m_player, &QMediaPlayer::mediaStatusChanged, this, [this](QMediaPlayer::MediaStatus status) {
        if (status == QMediaPlayer::LoadedMedia)
            m_player.pause();
    });
    connect(&m_player, &QMediaPlayer::errorOccurred, this, &FilmStrip::end);
    m_player.setVideoSink(&m_sink);
}

int FilmStrip::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_pictures.size());
}

QVariant FilmStrip::data(const QModelIndex &index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid) || role != PictureRole)
        return {};
    return m_pictures[index.row()];
}

QHash<int, QByteArray> FilmStrip::roleNames() const
{
    return {{PictureRole, "picture"}};
}

int FilmStrip::countFor(qreal shape, QSize picture)
{
    if (picture.isEmpty())
        return 1;
    return std::clamp(int(std::lround(shape * picture.height() / picture.width())), 1, kMost);
}

void FilmStrip::setSource(const QUrl &source)
{
    if (m_source == source)
        return;
    m_source = source;
    emit sourceChanged();
    begin();
}

void FilmStrip::setShape(qreal shape)
{
    if (qFuzzyCompare(m_shape, shape))
        return;
    const bool isFirst = m_shape <= 0;
    m_shape = shape;
    emit shapeChanged();
    // Later the same pictures only become wider or narrower.
    if (isFirst)
        begin();
}

void FilmStrip::begin()
{
    end();
    beginResetModel();
    m_pictures.clear();
    m_next = 0;
    endResetModel();
    if (m_shape > 0)
        m_player.setSource(m_source);
}

void FilmStrip::take(const QVideoFrame &frame)
{
    if (!frame.isValid() || m_player.source().isEmpty())
        return;
    // The first tells how large they are.
    if (m_pictures.isEmpty()) {
        const QImage first = frame.toImage();
        beginResetModel();
        m_pictures.resize(countFor(m_shape, first.size()));
        endResetModel();
        goTo(0);
        return;
    }
    // The part of it that fills its place.
    const QImage picture = frame.toImage().scaledToHeight(kHeight, Qt::SmoothTransformation);
    const int width = std::min(picture.width(), int(std::lround(kHeight * m_shape / double(m_pictures.size()))));
    m_pictures[m_next] = picture.copy((picture.width() - width) / 2, 0, width, kHeight);
    emit dataChanged(index(int(m_next)), index(int(m_next)), {PictureRole});
    goTo(m_next + 1);
}

void FilmStrip::goTo(qsizetype index)
{
    if (index >= m_pictures.size()) {
        end();
        return;
    }
    m_next = index;
    m_patience.start();
    m_player.setPosition((2 * index + 1) * m_player.duration() / (2 * m_pictures.size()));
}

// Lets go of the video, else the player goes on loading it.
void FilmStrip::end()
{
    m_patience.stop();
    m_player.setSource({});
}
