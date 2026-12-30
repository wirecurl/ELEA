#pragma once

#include "photolibrary.h"

#include <QCoreApplication>
#include <QLocale>
#include <QVariantMap>

// What the user is told when something needs their attention, somebody shares an album with them or guests sent files.
class Alerts
{
    Q_DECLARE_TR_FUNCTIONS(Alerts)

public:
    // An alert as PhotoLibrary::notices lists it.
    static QVariantMap entry(const elea::bridge::Alert &alert, const QLocale &locale = QLocale());
    // The same for an album.
    static QVariantMap entry(const elea::bridge::SharedAlbum &shared);
    // And for files of guests.
    static QVariantMap entry(const elea::bridge::GuestNotice &notice, const QLocale &locale = QLocale());
};
