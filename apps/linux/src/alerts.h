#pragma once

#include "photolibrary.h"

#include <QCoreApplication>
#include <QLocale>
#include <QVariantMap>

// What the user is told when something needs their attention.
class Alerts
{
    Q_DECLARE_TR_FUNCTIONS(Alerts)

public:
    // An alert as PhotoLibrary::notices lists it.
    static QVariantMap entry(const elea::bridge::Alert &alert, const QLocale &locale = QLocale());
};
