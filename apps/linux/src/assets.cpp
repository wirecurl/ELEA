#include "assets.h"

#include "countries.h"
#include "datetexts.h"
#include "photolibrary.h"

#include <QDateTime>
#include <QLocale>
#include <QTimeZone>
#include <QVariantMap>

#include <algorithm>
#include <array>
#include <chrono>

using namespace Qt::StringLiterals;

namespace {

// The bits of AssetRow::flags, as the library defines them.
constexpr quint32 kFavorite = 1;
constexpr quint32 kVideo = 1 << 1;
constexpr quint32 kLivePhoto = 1 << 2;
constexpr quint32 kTrashed = 1 << 4;
constexpr quint32 kShared = 1 << 5;
constexpr quint32 kEdited = 1 << 6;
constexpr quint32 kAlbumOnly = 1 << 7;
constexpr quint32 kRemovable = 1 << 8;
constexpr quint32 kSavable = 1 << 9;

constexpr unsigned kDecoderThreads = 4;

QDateTime wallClock(qint64 seconds)
{
    return QDateTime::fromSecsSinceEpoch(seconds, QTimeZone::UTC);
}

elea::bridge::ImageSize bridgeSize(ThumbnailSize size)
{
    switch (size) {
    case ThumbnailSize::Small:
        return elea::bridge::ImageSize::Small;
    case ThumbnailSize::Large:
        return elea::bridge::ImageSize::Large;
    case ThumbnailSize::Regular:
        break;
    }
    return elea::bridge::ImageSize::Regular;
}

QString monthOf(QDate date)
{
    return QLocale().toString(date, u"MMMM yyyy"_s);
}

PhotoLibrary::AlbumOrder toAlbumOrder(elea::bridge::AlbumOrder order)
{
    switch (order) {
    case elea::bridge::AlbumOrder::Newest:
        return PhotoLibrary::AlbumOrder::Newest;
    case elea::bridge::AlbumOrder::Added:
        return PhotoLibrary::AlbumOrder::Added;
    case elea::bridge::AlbumOrder::Oldest:
        break;
    }
    return PhotoLibrary::AlbumOrder::Oldest;
}

} // namespace

Assets::Assets(QObject *parent)
    : QObject(parent)
{
}

Assets::~Assets()
{
    closeAlbum();
}

void Assets::useLibrary(PhotoLibrary *library)
{
    m_library = library;
}

PhotoLibrary *Assets::library() const
{
    return m_library;
}

void Assets::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    closeAlbum();
    if (m_library)
        disconnect(m_library, nullptr, this, nullptr);
    m_library = library;
    m_loader.reset();
    if (m_library) {
        connect(m_library, &PhotoLibrary::changed, this, &Assets::reload);
        connect(m_library, &PhotoLibrary::noticesChanged, this, [this] {
            if (m_scope == Scope::Notice)
                reload();
        });
        connect(m_library, &PhotoLibrary::hiddenChanged, this, [this] {
            if (m_scope == Scope::Hidden)
                reload();
        });
        connect(m_library, &PhotoLibrary::albumRead, this, [this](const QString &id, PhotoLibrary::Problem problem) {
            if (id == m_openAlbum)
                emit albumRead(problem);
        });
        const elea::bridge::Library *bridge = &m_library->bridge();
        m_loader = std::make_unique<ThumbnailLoader>(
            [bridge](qint64 asset, ThumbnailSize size, const ThumbnailLoader::Meanwhile &meanwhile) {
                using State = ThumbnailLoader::State;
                // An unreachable server takes its time to be one, so what is kept comes first.
                ThumbnailLoader::Decoded missing{{}, 0, State::Missing};
                try {
                    const elea::bridge::Rendition kept = bridge->kept_image(asset, bridgeSize(size));
                    const QImage image = toQImage(kept.image);
                    if (!kept.stands_in)
                        return ThumbnailLoader::Decoded{image, kept.version};
                    meanwhile({image, kept.version, State::Awaited});
                    missing = {image, kept.version, State::Missing};
                } catch (const rust::Error &) {
                    // Nothing is kept, so the server is all there is.
                }
                try {
                    const elea::bridge::Rendition rendition = bridge->image(asset, bridgeSize(size));
                    return ThumbnailLoader::Decoded{toQImage(rendition.image), rendition.version};
                } catch (const rust::Error &) {
                    return missing;
                }
            },
            kDecoderThreads);
    }
    emit libraryChanged();
    load();
}

Assets::Scope Assets::scope() const
{
    return m_scope;
}

void Assets::setScope(Scope scope)
{
    if (m_scope == scope)
        return;
    m_scope = scope;
    changeScope();
}

QString Assets::scopeId() const
{
    return m_scopeId;
}

void Assets::setScopeId(const QString &id)
{
    if (m_scopeId == id)
        return;
    m_scopeId = id;
    changeScope();
}

void Assets::changeScope()
{
    emit scopeChanged();
    emit orderChanged();
    load();
}

void Assets::load()
{
    closeAlbum();
    reload();
    // Members of albums and people are fetched when they are opened, not with every refresh.
    if (!m_library || m_scopeId.isEmpty())
        return;
    if (m_scope == Scope::Album) {
        m_openAlbum = m_scopeId;
        m_library->bridge().open_album(toRust(m_openAlbum.toUtf8()));
    } else if (m_scope == Scope::Person) {
        m_library->bridge().refresh_members(bridgeScope());
    }
}

void Assets::closeAlbum()
{
    if (m_library && !m_openAlbum.isEmpty())
        m_library->bridge().close_album(toRust(m_openAlbum.toUtf8()));
    m_openAlbum.clear();
}

int Assets::count() const
{
    return int(m_assets.size());
}

int Assets::videoCount() const
{
    return m_videoCount;
}

bool Assets::chronological() const
{
    if (m_scope == Scope::Album)
        return m_albumOrder != PhotoLibrary::AlbumOrder::Added;
    if (m_scope == Scope::Search)
        return toQString(elea::bridge::search_with(toRust(m_scopeId.toUtf8())).text).isEmpty();
    return m_scope != Scope::Memory;
}

PhotoLibrary::AlbumOrder Assets::albumOrder() const
{
    return m_albumOrder;
}

void Assets::setAlbumOrder(PhotoLibrary::AlbumOrder order)
{
    if (m_albumOrder == order)
        return;
    m_albumOrder = order;
    emit orderChanged();
}

elea::bridge::Stack Assets::stackOf(qint64 key) const
{
    // A photo shown on its own is known without asking; another of a stack is not among those shown.
    if (const int index = indexOfKey(key); m_library && (index < 0 || stackSize(index) > 0)) {
        try {
            return m_library->bridge().stack(bridgeScope(), key);
        } catch (const rust::Error &) {
            // The store is unreadable; the photo is shown on its own.
        }
    }
    return {{}, -1};
}

QList<qint64> Assets::withStacks(const QList<qint64> &keys) const
{
    const bool stacked = std::ranges::any_of(keys, [this](qint64 key) { return stackSize(indexOfKey(key)) > 0; });
    if (!m_library || !stacked)
        return keys;
    try {
        const auto all = m_library->bridge().with_stacks(bridgeScope(), toRust(toKeys(keys)));
        return {all.begin(), all.end()};
    } catch (const rust::Error &) {
        // As above; what changes the assets fails and says why.
        return keys;
    }
}

void Assets::reload()
{
    if (!m_library) {
        setRows({});
        return;
    }
    const elea::bridge::Scope scope = bridgeScope();
    const bool named = m_scope == Scope::Collection || m_scope == Scope::Album || m_scope == Scope::Person
        || m_scope == Scope::Place || m_scope == Scope::Trip || m_scope == Scope::Memory
        || m_scope == Scope::Search || m_scope == Scope::Notice;
    if (named && m_scopeId.isEmpty()) {
        setRows({});
        return;
    }
    try {
        if (m_scope == Scope::Album)
            setAlbumOrder(toAlbumOrder(m_library->bridge().album_order(scope.id)));
        setRows(m_library->bridge().timeline(scope));
    } catch (const rust::Error &) {
        setRows({});
    }
}

void Assets::setRows(const rust::Vec<elea::bridge::AssetRow> &rows)
{
    std::vector<Asset> assets;
    assets.reserve(rows.size());
    int videos = 0;
    QHash<qint64, int> indexOfKey;
    indexOfKey.reserve(qsizetype(rows.size()));
    for (const elea::bridge::AssetRow &row : rows) {
        using namespace std::chrono;
        const auto days = floor<std::chrono::days>(sys_seconds(seconds(row.placed_time)));
        const year_month_day date(days);
        assets.push_back({row.key, row.local_time, row.ratio, QRgb(0xff000000 | row.color), row.flags,
                          row.duration_ms, row.version, int(row.stack), int(days.time_since_epoch().count()),
                          int(date.year()) * 12 + int(unsigned(date.month())) - 1});
        indexOfKey.insert(row.key, int(assets.size() - 1));
        if (row.flags & kVideo)
            ++videos;
    }
    m_assets = std::move(assets);
    m_indexOfKey = std::move(indexOfKey);
    m_videoCount = videos;
    m_places.clear();
    emit reset();
}

elea::bridge::AssetRow Assets::row(int index) const
{
    const Asset &asset = m_assets[size_t(index)];
    return {asset.key, asset.localTime, asset.day * 86'400LL, asset.ratio, asset.color & 0xffffff, asset.flags,
            asset.durationMs, asset.version, quint32(asset.stack)};
}

bool Assets::valid(int index) const
{
    return index >= 0 && size_t(index) < m_assets.size();
}

qint64 Assets::assetKey(int index) const
{
    return valid(index) ? m_assets[size_t(index)].key : -1;
}

int Assets::dayKey(int index) const
{
    return m_assets[size_t(index)].day;
}

int Assets::monthKey(int index) const
{
    return m_assets[size_t(index)].month;
}

qreal Assets::aspectRatio(int index) const
{
    return valid(index) ? m_assets[size_t(index)].ratio : 1.5;
}

QColor Assets::averageColor(int index) const
{
    return valid(index) ? QColor(m_assets[size_t(index)].color) : QColor(40, 40, 40);
}

quint32 Assets::version(int index) const
{
    return valid(index) ? m_assets[size_t(index)].version : 0;
}

bool Assets::isFavorite(int index) const
{
    return valid(index) && (m_assets[size_t(index)].flags & kFavorite);
}

QImage Assets::placeholder(int index) const
{
    if (!m_library || !valid(index))
        return {};
    try {
        return toQImage(m_library->bridge().placeholder(m_assets[size_t(index)].key));
    } catch (const rust::Error &) {
        return {};
    }
}

ThumbnailLoader *Assets::loader() const
{
    return m_loader.get();
}

int Assets::indexOfKey(qint64 key) const
{
    return m_indexOfKey.value(key, -1);
}

bool Assets::isVideo(int index) const
{
    return valid(index) && (m_assets[size_t(index)].flags & kVideo);
}

bool Assets::isLivePhoto(int index) const
{
    return valid(index) && (m_assets[size_t(index)].flags & kLivePhoto);
}

bool Assets::isEdited(int index) const
{
    return valid(index) && (m_assets[size_t(index)].flags & kEdited);
}

bool Assets::isAlbumOnly(int index) const
{
    return valid(index) && (m_assets[size_t(index)].flags & kAlbumOnly);
}

bool Assets::isRemovable(int index) const
{
    return valid(index) && (m_assets[size_t(index)].flags & kRemovable);
}

bool Assets::isSavable(int index) const
{
    return valid(index) && (!isAlbumOnly(index) || (m_assets[size_t(index)].flags & kSavable));
}

bool Assets::isShared(int index) const
{
    return valid(index) && (m_assets[size_t(index)].flags & kShared);
}

bool Assets::isTrashed(int index) const
{
    return valid(index) && (m_assets[size_t(index)].flags & kTrashed);
}

int Assets::stackSize(int index) const
{
    return valid(index) ? m_assets[size_t(index)].stack : 0;
}

QString Assets::durationText(int index) const
{
    if (!isVideo(index))
        return {};
    const qint64 seconds = (m_assets[size_t(index)].durationMs + 500) / 1000;
    if (seconds >= 3600)
        return u"%1:%2:%3"_s.arg(seconds / 3600).arg(seconds / 60 % 60, 2, 10, u'0').arg(seconds % 60, 2, 10, u'0');
    return u"%1:%2"_s.arg(seconds / 60).arg(seconds % 60, 2, 10, u'0');
}

QString Assets::dateText(int index, Span span) const
{
    if (!valid(index))
        return {};
    const QDate date = wallClock(m_assets[size_t(index)].localTime).date();
    switch (span) {
    case Span::Year:
        return QString::number(date.year());
    case Span::Month:
        return monthOf(date);
    case Span::Day:
        break;
    }
    const QLocale locale;
    return locale.toString(date, dateFormat(locale));
}

QString Assets::longDateText(int index) const
{
    return valid(index) ? QLocale().toString(wallClock(m_assets[size_t(index)].localTime).date(), QLocale::LongFormat)
                        : QString();
}

QDate Assets::placedOn(int index) const
{
    return QDate(1970, 1, 1).addDays(m_assets[size_t(index)].day);
}

QString Assets::monthText(int index) const
{
    if (!valid(index))
        return {};
    const QString month = monthOf(placedOn(index));
    switch (placedBy()) {
    case PlacedBy::Added:
        return tr("Added in %1").arg(month);
    case PlacedBy::Edited:
        return tr("Edited in %1").arg(month);
    case PlacedBy::Capture:
        break;
    }
    return month;
}

QString Assets::dayText(int index) const
{
    if (!valid(index))
        return {};
    const QDate date = placedOn(index);
    const QLocale locale;
    return locale.toString(date, dateFormat(locale, date.year() != QDate::currentDate().year()));
}

QString Assets::weekdayText(int index) const
{
    return valid(index) ? QLocale().toString(placedOn(index), u"dddd"_s) : QString();
}

QString Assets::timeText(int index) const
{
    return valid(index) ? QLocale().toString(wallClock(m_assets[size_t(index)].localTime).time(), QLocale::ShortFormat)
                        : QString();
}

QString Assets::place(int index) const
{
    if (!m_library || !valid(index))
        return {};
    const qint64 key = m_assets[size_t(index)].key;
    if (const auto it = m_places.constFind(key); it != m_places.cend())
        return *it;
    QString city;
    try {
        city = toQString(m_library->bridge().place(key, namesInGerman()));
    } catch (const rust::Error &) {
        // The asset vanished in a refresh; it has no place to show.
    }
    m_places.insert(key, city);
    return city;
}

QString Assets::placesText(int index, Span span) const
{
    if (!valid(index))
        return {};
    const int first = sectionStart(index, span);
    const int end = first + sectionSize(index, span);
    QHash<QString, int> counts;
    for (int i = first; i < end; ++i) {
        if (const QString city = place(i); !city.isEmpty())
            ++counts[city];
    }
    std::vector<std::pair<int, QString>> ranked;
    for (auto it = counts.cbegin(); it != counts.cend(); ++it)
        ranked.emplace_back(-it.value(), it.key());
    std::ranges::sort(ranked);
    switch (ranked.size()) {
    case 0:
        return {};
    case 1:
        return ranked[0].second;
    case 2:
        return tr("%1 and %2").arg(ranked[0].second, ranked[1].second);
    default:
        return tr("%1, %2 and %n more", nullptr, int(ranked.size() - 2)).arg(ranked[0].second, ranked[1].second);
    }
}

Assets::PlacedBy Assets::placedBy() const
{
    if (m_scope == Scope::Collection && m_scopeId == u"recentlyAdded")
        return PlacedBy::Added;
    if (m_scope == Scope::Collection && m_scopeId == u"recentlyEdited")
        return PlacedBy::Edited;
    return PlacedBy::Capture;
}

int Assets::spanKey(size_t index, Span span) const
{
    switch (span) {
    case Span::Day:
        return m_assets[index].day;
    case Span::Month:
        return m_assets[index].month;
    case Span::Year:
        break;
    }
    return m_assets[index].month / 12;
}

int Assets::sectionStart(int index, Span span) const
{
    if (!valid(index))
        return -1;
    const int wanted = spanKey(size_t(index), span);
    auto first = size_t(index);
    while (first > 0 && spanKey(first - 1, span) == wanted)
        --first;
    return int(first);
}

int Assets::sectionSize(int index, Span span) const
{
    if (!valid(index))
        return 0;
    const int wanted = spanKey(size_t(index), span);
    auto last = size_t(index);
    while (last + 1 < m_assets.size() && spanKey(last + 1, span) == wanted)
        ++last;
    return int(last) - sectionStart(index, span) + 1;
}

int Assets::coverIndex(int index, Span span) const
{
    if (!valid(index))
        return -1;
    const int first = sectionStart(index, span);
    const int end = first + sectionSize(index, span);
    for (int i = first; i < end; ++i) {
        if (isFavorite(i) && !isVideo(i))
            return i;
    }
    const int middle = first + (end - first) / 2;
    for (int distance = 0; distance <= end - first; ++distance) {
        for (const int i : {middle - distance, middle + distance}) {
            if (i >= first && i < end && !isVideo(i))
                return i;
        }
    }
    return middle;
}

QVariantList Assets::sections(Span span) const
{
    QVariantList result;
    size_t first = 0;
    for (size_t i = 1; i <= m_assets.size(); ++i) {
        if (i == m_assets.size() || spanKey(i, span) != spanKey(first, span)) {
            result.append(QVariantMap{{u"index"_s, int(first)}, {u"count"_s, int(i - first)}});
            first = i;
        }
    }
    return result;
}

elea::bridge::Scope Assets::bridgeScope() const
{
    using elea::bridge::ScopeKind;
    static constexpr std::array kKinds{ScopeKind::Library, ScopeKind::Favorites, ScopeKind::Collection,
                                       ScopeKind::Archive, ScopeKind::Trash, ScopeKind::Album, ScopeKind::Person,
                                       ScopeKind::Place, ScopeKind::Trip, ScopeKind::Memory, ScopeKind::Search,
                                       ScopeKind::Notice, ScopeKind::Hidden};
    return {kKinds[size_t(m_scope)], rust::String(m_scopeId.toStdString())};
}
