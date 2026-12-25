#pragma once

#include <QString>
#include <QVariantList>

// The collections, which the server and the library know by their keys, as the user reads them.

// Empty for a key this version does not know.
QString collectionName(const QString &id);
// Whether it goes by what the user did, and not by what kind of photo it holds.
bool isCollectionForYou(const QString &id);
// All of them as [{value, label}], in the order they are listed in.
QVariantList collectionChoices();
