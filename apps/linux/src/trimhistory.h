#pragma once

#include "historymodel.h"
#include "trimdraft.h"

#include <QPointer>

#include <vector>

// Every part a video ever showed, and all of it as the last.
class TrimHistory : public HistoryModel
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    Q_PROPERTY(TrimDraft *draft READ draft WRITE setDraft NOTIFY draftChanged)
    // Whether someone looks at it. Only then it is asked for.
    Q_PROPERTY(bool active READ isActive WRITE setActive NOTIFY activeChanged)

public:
    using HistoryModel::HistoryModel;

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;

    PhotoLibrary *library() const { return m_library; }
    void setLibrary(PhotoLibrary *library);
    TrimDraft *draft() const { return m_draft; }
    void setDraft(TrimDraft *draft);
    bool isActive() const { return m_active; }
    void setActive(bool active);
    bool isLoading() const override { return m_loading; }
    PhotoLibrary::Problem problem() const override { return m_problem; }

    void choose(int row) override;
    void load() override;

    // Lists what the library answered.
    void setResult(const elea::bridge::TrimHistory &history);

signals:
    void libraryChanged();
    void draftChanged();
    void activeChanged();

private:
    struct Row
    {
        QString title;
        QString detail;
        qint64 start = 0;
        qint64 end = 0;
    };

    void reopen();
    void retry();
    void mark();

    QPointer<PhotoLibrary> m_library;
    QPointer<TrimDraft> m_draft;
    bool m_active = false;
    bool m_loading = false;
    bool m_known = false;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    // Skips what was asked for another video.
    quint64 m_generation = 0;
    std::vector<Row> m_rows;
    // The latest that the draft shows; the same part may have been chosen more than once.
    int m_current = -1;
};
