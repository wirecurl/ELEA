#pragma once

#include "editlooks.h"

#include <QList>
#include <QObject>
#include <QPointer>
#include <QTimer>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

#include <memory>

// Lays the look or preset chosen in an editor on many photos, fitted to each of them. All of them are saved at once at
// the end; until then it can be stopped without a trace.
class LookRun : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // As for PhotoEditor.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library MEMBER m_library)
    // The photos it is for, without the assets that were left out: videos, photos only a later version can edit, and
    // what others show through an album.
    Q_PROPERTY(int count READ count NOTIFY sorted)
    Q_PROPERTY(int videos READ videos NOTIFY sorted)
    Q_PROPERTY(int later READ later NOTIFY sorted)
    Q_PROPERTY(int others READ others NOTIFY sorted)
    Q_PROPERTY(bool running READ isRunning NOTIFY runningChanged)
    // How many of the photos it has looked at.
    Q_PROPERTY(int done READ done NOTIFY progressed)
    // How many photos it could not be fitted to, the first of them, and why. The next run is for these alone.
    Q_PROPERTY(int missed READ missed NOTIFY missedChanged)
    Q_PROPERTY(QVariantList named READ named NOTIFY missedChanged)
    Q_PROPERTY(EditLooks::Problem reason READ reason NOTIFY missedChanged)

public:
    explicit LookRun(QObject *parent = nullptr);
    ~LookRun() override;

    int count() const;
    int videos() const;
    int later() const;
    int others() const;
    bool isRunning() const;
    int done() const;
    int missed() const;
    QVariantList named() const;
    EditLooks::Problem reason() const;

    // Sorts out what the next run is for.
    Q_INVOKABLE void ask(const QList<qint64> &keys);
    // The photo to choose the look on. Of those whose picture is kept here with `offline`; -1 when there is none.
    Q_INVOKABLE qint64 example(bool offline) const;
    // Ends in finished() or failed(), with saved() before when there is something to take back.
    Q_INVOKABLE void start(PhotoEditor *editor);
    // Ends the run without any of these. Of one whose edits are saved by then saved() still tells.
    Q_INVOKABLE void stop();

    // What the library found.
    void setPhotos(const elea::bridge::StylablePhotos &found);
    // What came of the run.
    void setResult(const elea::bridge::PhotosStyled &styled);

signals:
    void sorted();
    void runningChanged();
    void progressed();
    void missedChanged();
    // `count` photos show differently now, which Library.undoEdits(undo) takes back.
    void saved(int count, const QString &undo);
    // All that could be done is done; there may be photos it missed.
    void finished();
    void failed(PhotoLibrary::Problem problem, const QString &details);

private:
    void end();
    void tellSaved(const elea::bridge::PhotosEdited &edited);
    void setMissed(QList<qint64> keys, EditLooks::Problem reason);

    QPointer<PhotoLibrary> m_library;
    QList<qint64> m_photos;
    int m_videos = 0;
    int m_later = 0;
    int m_others = 0;
    QList<qint64> m_missed;
    EditLooks::Problem m_reason = EditLooks::Problem::None;
    // Null while none runs.
    std::shared_ptr<const rust::Box<elea::bridge::Styling>> m_run;
    int m_done = 0;
    QTimer m_clock;
};
