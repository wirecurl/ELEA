#include "collections.h"

#include <QCoreApplication>
#include <QVariantMap>

#include <algorithm>
#include <array>

using namespace Qt::StringLiterals;

namespace {

struct Collection
{
    QLatin1StringView id;
    const char *name;
    bool forYou;
};

constexpr std::array kCollections{
    Collection{"recentlyAdded"_L1, QT_TRANSLATE_NOOP("Collections", "Recently added"), true},
    Collection{"recentlyEdited"_L1, QT_TRANSLATE_NOOP("Collections", "Recently edited"), true},
    Collection{"takenByMe"_L1, QT_TRANSLATE_NOOP("Collections", "Taken by me"), true},
    Collection{"videos"_L1, QT_TRANSLATE_NOOP("Collections", "Videos"), false},
    Collection{"livePhotos"_L1, QT_TRANSLATE_NOOP("Collections", "Live Photos"), false},
    Collection{"selfies"_L1, QT_TRANSLATE_NOOP("Collections", "Selfies"), false},
    Collection{"panoramas"_L1, QT_TRANSLATE_NOOP("Collections", "Panoramas"), false},
    Collection{"bursts"_L1, QT_TRANSLATE_NOOP("Collections", "Bursts"), false},
    Collection{"screenshots"_L1, QT_TRANSLATE_NOOP("Collections", "Screenshots"), false},
    Collection{"raw"_L1, QT_TRANSLATE_NOOP("Collections", "RAW"), false},
    Collection{"documents"_L1, QT_TRANSLATE_NOOP("Collections", "Documents"), false},
    Collection{"receipts"_L1, QT_TRANSLATE_NOOP("Collections", "Receipts"), false},
    Collection{"handwriting"_L1, QT_TRANSLATE_NOOP("Collections", "Handwriting"), false},
    Collection{"illustrations"_L1, QT_TRANSLATE_NOOP("Collections", "Illustrations"), false},
    Collection{"qrCodes"_L1, QT_TRANSLATE_NOOP("Collections", "QR codes"), false},
};

QString nameOf(const Collection &collection)
{
    return QCoreApplication::translate("Collections", collection.name);
}

} // namespace

QString collectionName(const QString &id)
{
    const auto *const found = std::ranges::find(kCollections, id, &Collection::id);
    return found != kCollections.end() ? nameOf(*found) : QString();
}

bool isCollectionForYou(const QString &id)
{
    const auto *const found = std::ranges::find(kCollections, id, &Collection::id);
    return found != kCollections.end() && found->forYou;
}

QVariantList collectionChoices()
{
    QVariantList choices;
    for (const Collection &collection : kCollections)
        choices.append(QVariantMap{{u"value"_s, QString(collection.id)}, {u"label"_s, nameOf(collection)}});
    return choices;
}
