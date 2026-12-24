#pragma once

#include "photoeditor.h"

#include <QAbstractListModel>
#include <QHash>
#include <QImage>
#include <QPointer>
#include <QSet>
#include <QtQml/qqmlregistration.h>

#include <atomic>
#include <memory>
#include <optional>
#include <vector>

// Every state of the photo in an editor, the newest first: the steps since it was opened, all that was ever saved with
// the steps that led to it, and the original.
class EditHistory : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    // As for PhotoEditor.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY editorChanged)
    // Whether someone looks at it. Only then it is asked for and drawn.
    Q_PROPERTY(bool active READ isActive WRITE setActive NOTIFY activeChanged)
    // Whether what was saved is on its way.
    Q_PROPERTY(bool loading READ isLoading NOTIFY loaded)
    // Why what was saved is not listed.
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY loaded)

public:
    enum Role {
        TitleRole = Qt::UserRole + 1,
        // By whom and when it was saved.
        DetailRole,
        // Whether it was saved, or came about since the photo was opened.
        SavedRole,
        // Null until it is drawn.
        PictureRole,
        CurrentRole,
        // Whether the photo can go back to it: not to what only a later version knows.
        UsableRole,
        // Whether it is a step of the version above it.
        StepRole,
        // How many steps led to it.
        StepsRole,
        // Whether these are listed.
        OpenRole
    };

    explicit EditHistory(QObject *parent = nullptr);
    ~EditHistory() override;

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    bool isActive() const;
    void setActive(bool active);
    bool isLoading() const;
    PhotoLibrary::Problem problem() const;

    // Shows the photo as it is in a row.
    Q_INVOKABLE void choose(int row);
    // Lists the steps of a version, or no longer.
    Q_INVOKABLE void setOpen(int row, bool open);
    // Asks once more for what was saved.
    Q_INVOKABLE void load();

    // Lists what the library loaded.
    void setResult(elea::bridge::OpenedHistory opened);

signals:
    void editorChanged();
    void activeChanged();
    void loaded();

private:
    using Stage = rust::Box<elea::bridge::Stage>;

    struct Row
    {
        // Names it among all rows.
        QString id;
        QString title;
        QString detail = {};
        bool saved = false;
        bool current = false;
        bool isStep = false;
        int steps = 0;
        bool open = false;
        // Of the steps since the photo was opened; none for what has to become one first.
        std::optional<std::uint32_t> step = {};
        qint64 version = 0;
        std::shared_ptr<const Stage> stage;
        QImage picture = {};
    };

    void reopen();
    void retry();
    std::vector<Row> build() const;
    void list();
    void draw();

    QPointer<PhotoEditor> m_editor;
    QPointer<PhotoLibrary> m_library;
    bool m_active = false;
    bool m_loading = false;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    // None until it is loaded.
    std::optional<rust::Box<elea::bridge::History>> m_history;
    // Skips what was asked for another photo.
    quint64 m_generation = 0;
    // The versions whose steps are listed.
    QSet<qint64> m_open;
    std::vector<Row> m_rows;
    // Ends the work on what nobody waits for any more.
    std::shared_ptr<std::atomic_bool> m_stopped;
};
