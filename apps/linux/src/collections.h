#pragma once

#include "photolibrary.h"

#include <QString>
#include <QVariantList>

// The collections, which the server and the library know by their keys, as the user reads them.

// Empty for a key this version does not know.
QString collectionName(const QString &id);
PhotoLibrary::CollectionGroup collectionGroup(const QString &id);
// All of them as [{value, label, recognised}], in the order they are listed in.
QVariantList collectionChoices();
