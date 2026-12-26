#include "collections.h"

#include <QCoreApplication>
#include <QVariantMap>

#include <algorithm>
#include <array>

using namespace Qt::StringLiterals;

namespace {

using Content = PhotoLibrary::Content;
using Group = PhotoLibrary::CollectionGroup;

struct Collection
{
    QLatin1StringView id;
    const char *name;
    Group group;
    std::optional<Content> content;
};

constexpr std::array kCollections{
    Collection{"recentlyAdded"_L1, QT_TRANSLATE_NOOP("Collections", "Recently added"), Group::ForYou, {}},
    Collection{"recentlyEdited"_L1, QT_TRANSLATE_NOOP("Collections", "Recently edited"), Group::ForYou, {}},
    Collection{"takenByMe"_L1, QT_TRANSLATE_NOOP("Collections", "Taken by me"), Group::ForYou, {}},
    Collection{"videos"_L1, QT_TRANSLATE_NOOP("Collections", "Videos"), Group::MediaTypes, {}},
    Collection{"livePhotos"_L1, QT_TRANSLATE_NOOP("Collections", "Live Photos"), Group::MediaTypes, {}},
    Collection{"selfies"_L1, QT_TRANSLATE_NOOP("Collections", "Selfies"), Group::MediaTypes, {}},
    Collection{"panoramas"_L1, QT_TRANSLATE_NOOP("Collections", "Panoramas"), Group::MediaTypes, {}},
    Collection{"bursts"_L1, QT_TRANSLATE_NOOP("Collections", "Bursts"), Group::MediaTypes, {}},
    Collection{"screenshots"_L1, QT_TRANSLATE_NOOP("Collections", "Screenshots"), Group::MediaTypes, {}},
    Collection{"raw"_L1, QT_TRANSLATE_NOOP("Collections", "RAW"), Group::MediaTypes, {}},
    Collection{"documents"_L1, QT_TRANSLATE_NOOP("Collections", "Documents"), Group::Content, Content::Document},
    Collection{"receipts"_L1, QT_TRANSLATE_NOOP("Collections", "Receipts"), Group::Content, Content::Receipt},
    Collection{"handwriting"_L1, QT_TRANSLATE_NOOP("Collections", "Handwriting"), Group::Content, Content::Handwriting},
    Collection{"illustrations"_L1, QT_TRANSLATE_NOOP("Collections", "Illustrations"), Group::Content, Content::Illustration},
    Collection{"qrCodes"_L1, QT_TRANSLATE_NOOP("Collections", "QR codes"), Group::Content, {}},
};

QString nameOf(const Collection &collection)
{
    return QCoreApplication::translate("Collections", collection.name);
}

const Collection *find(const QString &id)
{
    const auto found = std::ranges::find(kCollections, id, &Collection::id);
    return found != kCollections.end() ? &*found : nullptr;
}

} // namespace

QString collectionName(const QString &id)
{
    const Collection *collection = find(id);
    return collection != nullptr ? nameOf(*collection) : QString();
}

PhotoLibrary::CollectionGroup collectionGroup(const QString &id)
{
    const Collection *collection = find(id);
    return collection != nullptr ? collection->group : Group::MediaTypes;
}

std::optional<PhotoLibrary::Content> collectionContent(const QString &id)
{
    const Collection *collection = find(id);
    return collection != nullptr ? collection->content : std::nullopt;
}

QString contentName(PhotoLibrary::Content content)
{
    switch (content) {
    case Content::Document:
        return QCoreApplication::translate("Collections", "Document", "what a photo shows");
    case Content::Receipt:
        return QCoreApplication::translate("Collections", "Receipt", "what a photo shows");
    case Content::Handwriting:
        return QCoreApplication::translate("Collections", "Handwriting", "what a photo shows");
    case Content::Illustration:
        return QCoreApplication::translate("Collections", "Illustration", "what a photo shows");
    }
    Q_UNREACHABLE_RETURN(QString());
}

QVariantList collectionChoices()
{
    QVariantList choices;
    for (const Collection &collection : kCollections)
        choices.append(QVariantMap{{u"value"_s, QString(collection.id)},
                                   {u"label"_s, nameOf(collection)},
                                   {u"recognised"_s, collection.group == Group::Content}});
    return choices;
}
