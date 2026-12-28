#pragma once

#include "photolibrary.h"

#include <QImage>
#include <QObject>
#include <QPointer>
#include <QSizeF>
#include <QTimer>
#include <QtQml/qqmlregistration.h>

#include <atomic>
#include <chrono>
#include <memory>
#include <optional>

// One photo with all its pixels, which come in the background: out of its file, or from the server where this computer
// cannot read that, as a RAW. It is only there while it is wanted, for it may take hundreds of megabytes.
class FullPicture : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY wantedChanged)
    // -1 for none.
    Q_PROPERTY(qint64 key READ key WRITE setKey NOTIFY wantedChanged)
    // Another one for the same photo is another picture of it.
    Q_PROPERTY(QString version READ version WRITE setVersion NOTIFY wantedChanged)
    // Whether it is the photo without its edit.
    Q_PROPERTY(bool unedited READ isUnedited WRITE setUnedited NOTIFY wantedChanged)
    // How it lies, if known: a file that this computer reads as another shape is left to the server.
    Q_PROPERTY(QSizeF shape READ shape WRITE setShape NOTIFY wantedChanged)
    // How many pixels there may be; a larger photo is made smaller. 0 for any number.
    Q_PROPERTY(int most READ most WRITE setMost NOTIFY wantedChanged)
    // Whether it is in Display P3 instead of sRGB, to be drawn from.
    Q_PROPERTY(bool wide READ isWide WRITE setWide NOTIFY wantedChanged)
    Q_PROPERTY(Status status READ status NOTIFY changed)
    // Of what came.
    Q_PROPERTY(QSize pixels READ pixels NOTIFY changed)

public:
    // Unmade: the server has yet to draw the edit.
    enum class Status { None, Loading, Ready, Unmade, Offline, Failed };
    Q_ENUM(Status)

    explicit FullPicture(QObject *parent = nullptr);
    ~FullPicture() override;

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    qint64 key() const;
    void setKey(qint64 key);
    QString version() const;
    void setVersion(const QString &version);
    bool isUnedited() const;
    void setUnedited(bool unedited);
    QSizeF shape() const;
    void setShape(QSizeF shape);
    int most() const;
    void setMost(int most);
    bool isWide() const;
    void setWide(bool wide);
    Status status() const;
    QSize pixels() const;
    // RGBX, as the photo is displayed; null unless it is ready.
    QImage image() const;

    // Shows a picture as if it had come.
    void setImage(const QImage &image);

    // How long to wait before a server is asked again that was making a picture so many times; nothing when it is enough.
    static std::optional<std::chrono::milliseconds> waitAfter(int tries);
    // The picture in a file with at most so many pixels in one of the two spaces, which it names, or null.
    static QImage decoded(const QByteArray &file, int most, bool wide = false);

signals:
    void wantedChanged();
    void changed();

private:
    void restart();
    void load();
    void take(elea::bridge::FullSizeState state, elea::bridge::ErrorKind error, const QImage &image);
    void setStatus(Status status, const QImage &image = {});

    QPointer<PhotoLibrary> m_library;
    qint64 m_key = -1;
    QString m_version;
    bool m_unedited = false;
    QSizeF m_shape;
    int m_most = 0;
    bool m_wide = false;
    Status m_status = Status::None;
    QImage m_image;
    // What several properties changed is asked for once; later, when the server is to be asked again.
    QTimer m_ask;
    int m_tries = 0;
    // Whether what is being loaded is still wanted.
    std::shared_ptr<std::atomic_bool> m_wanted;
};
