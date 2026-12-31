#pragma once

#include "historymodel.h"
#include "photoeditor.h"
#include "photoversions.h"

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
class EditHistory : public HistoryModel
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY editorChanged)
    // Whether someone looks at it. Only then it is asked for and drawn.
    Q_PROPERTY(bool active READ isActive WRITE setActive NOTIFY activeChanged)
    // Those of the same photo; without any, or without a server that keeps some, nothing can be kept.
    Q_PROPERTY(PhotoVersions *versions READ versions WRITE setVersions NOTIFY versionsChanged)

public:
    explicit EditHistory(QObject *parent = nullptr);
    ~EditHistory() override;

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    bool isActive() const;
    void setActive(bool active);
    PhotoVersions *versions() const;
    void setVersions(PhotoVersions *versions);
    bool isLoading() const override;
    PhotoLibrary::Problem problem() const override;

    void choose(int row) override;
    void setOpen(int row, bool open) override;
    void load() override;
    QString suggestedName(int row) const override;
    bool keep(int row, const QString &name) override;

    // Lists what the library loaded.
    void setResult(elea::bridge::OpenedHistory opened);

signals:
    // A state cannot be gone back to, as the subject of a mask in it cannot be had.
    void refused(PhotoLibrary::Problem problem);
    void editorChanged();
    void activeChanged();
    void versionsChanged();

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
        QString keptAs = {};
        // What to keep; null for what cannot be.
        std::shared_ptr<const PhotoVersions::State> state = {};
        QImage picture = {};
    };

    void reopen();
    void retry();
    std::vector<Row> build() const;
    void name(Row &row, std::uint32_t version, const QString &named) const;
    void list();
    void draw();
    void goBackTo(const Stage &stage);

    QPointer<PhotoEditor> m_editor;
    QPointer<PhotoLibrary> m_library;
    QPointer<PhotoVersions> m_versions;
    bool m_active = false;
    bool m_loading = false;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    // None until it is loaded.
    std::optional<rust::Box<elea::bridge::History>> m_history;
    // Skips what was asked for another photo.
    quint64 m_generation = 0;
    // Skips going back to a state once something else was chosen, changed or saved.
    quint64 m_choice = 0;
    // The versions whose steps are listed.
    QSet<qint64> m_open;
    std::vector<Row> m_rows;
    // Ends the work on what nobody waits for any more.
    std::shared_ptr<std::atomic_bool> m_stopped;
};
