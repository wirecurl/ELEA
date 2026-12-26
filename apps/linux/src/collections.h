#pragma once

#include "photolibrary.h"

#include <QString>
#include <QVariantList>

#include <optional>

// The collections, which the server and the library know by their keys, as the user reads them.

// Empty for a key this version does not know.
QString collectionName(const QString &id);
PhotoLibrary::CollectionGroup collectionGroup(const QString &id);
// What the photos in it were recognised as; nothing where the user cannot correct that.
std::optional<PhotoLibrary::Content> collectionContent(const QString &id);
QString contentName(PhotoLibrary::Content content);
// All of them as [{value, label, recognised}], in the order they are listed in.
QVariantList collectionChoices();
