#pragma once

#include "photolibrary.h"

#include <QAbstractListModel>
#include <QtQml/qqmlregistration.h>

// The states of a photo or video that an editor can go back to, the newest first.
class HistoryModel : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("The editors have histories of their own.")
    // As for PhotoEditor.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    // Whether what was saved is on its way.
    Q_PROPERTY(bool loading READ isLoading NOTIFY loaded)
    // Why what was saved is not listed.
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY loaded)

public:
    enum Role {
        TitleRole = Qt::UserRole + 1,
        // By whom and when it was saved.
        DetailRole,
        // Whether it was saved, or came about since the editor was opened.
        SavedRole,
        // Null until it is drawn, and for a video.
        PictureRole,
        CurrentRole,
        // Whether one can go back to it: not to what only a later version knows.
        UsableRole,
        // Whether it is a step of the version above it.
        StepRole,
        // How many steps led to it.
        StepsRole,
        // Whether these are listed.
        OpenRole
    };

    using QAbstractListModel::QAbstractListModel;

    QHash<int, QByteArray> roleNames() const override;

    virtual bool isLoading() const = 0;
    virtual PhotoLibrary::Problem problem() const = 0;

    // Goes back to a row.
    Q_INVOKABLE virtual void choose(int row) = 0;
    // Lists the steps of a version, or no longer.
    Q_INVOKABLE virtual void setOpen(int row, bool open);
    // Asks once more for what was saved.
    Q_INVOKABLE virtual void load() = 0;

signals:
    void loaded();

protected:
    // Who saved a version and when; what became of it since.
    static QString detailOf(const QString &author, qint64 savedAt, bool isUndone);
};
