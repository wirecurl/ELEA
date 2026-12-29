#pragma once

#include "photolibrary.h"

#include <QGeoCoordinate>
#include <QObject>
#include <QPointer>
#include <QTimer>
#include <QUrl>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

#include <optional>
#include <utility>

// The model alone when it already names the maker, as in "Canon EOS R6".
QString cameraName(const QString &make, const QString &model);

// What the server knows about one asset beyond the timeline, formatted for the info panel.
// Fetched in the background whenever the asset or the library changes; texts are empty where
// unknown.
class AssetInfo : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    // -1 for none.
    Q_PROPERTY(qint64 key READ key WRITE setKey NOTIFY keyChanged)
    // The album the asset is shown in, which says more of it than the library; empty for none.
    Q_PROPERTY(QString album READ album WRITE setAlbum NOTIFY albumChanged)
    // Off, the server is only asked about an asset with faces, for what it knows about those.
    Q_PROPERTY(bool detailed READ detailed WRITE setDetailed NOTIFY detailedChanged)
    Q_PROPERTY(Status status READ status NOTIFY changed)
    // Why the details could not be fetched; meaningful when the status is Failed.
    Q_PROPERTY(PhotoLibrary::Problem problem READ problem NOTIFY changed)
    Q_PROPERTY(QString fileName READ fileName NOTIFY changed)
    // The file type as its extension names it, such as HEIC.
    Q_PROPERTY(QString format READ format NOTIFY changed)
    Q_PROPERTY(QString dimensions READ dimensions NOTIFY changed)
    Q_PROPERTY(QString megapixels READ megapixels NOTIFY changed)
    Q_PROPERTY(QString fileSize READ fileSize NOTIFY changed)
    Q_PROPERTY(QString caption READ caption NOTIFY changed)
    Q_PROPERTY(QString camera READ camera NOTIFY changed)
    Q_PROPERTY(QString lens READ lens NOTIFY changed)
    Q_PROPERTY(QString aperture READ aperture NOTIFY changed)
    Q_PROPERTY(QString exposure READ exposure NOTIFY changed)
    Q_PROPERTY(QString iso READ iso NOTIFY changed)
    Q_PROPERTY(QString focalLength READ focalLength NOTIFY changed)
    Q_PROPERTY(QString location READ location NOTIFY changed)
    // Invalid without one.
    Q_PROPERTY(QGeoCoordinate coordinate READ coordinate NOTIFY changed)
    Q_PROPERTY(QString coordinates READ coordinates NOTIFY changed)
    // That the user corrected the time or the location and what the file says; empty when they did not.
    Q_PROPERTY(QString correctedTime READ correctedTime NOTIFY changed)
    Q_PROPERTY(QString correctedLocation READ correctedLocation NOTIFY changed)
    // The place on OpenStreetMap; empty without coordinates.
    Q_PROPERTY(QUrl mapUrl READ mapUrl NOTIFY changed)
    // The library the asset is in on an Elea server; empty on Immich.
    Q_PROPERTY(QString libraryName READ libraryName NOTIFY changed)
    // Who added the asset to the shared library; empty for a personal one or when unknown.
    Q_PROPERTY(QString contributor READ contributor NOTIFY changed)
    // Who put the asset into the album; empty if that was the user, or nobody has told.
    Q_PROPERTY(QString addedToAlbum READ addedToAlbum NOTIFY changed)
    // Whether the user sees it through the album alone. Then nothing is known but its size, who added it and when it
    // was taken, unless it is undated; the server is not asked.
    Q_PROPERTY(bool albumOnly READ isAlbumOnly NOTIFY changed)
    Q_PROPERTY(bool undated READ isUndated NOTIFY changed)
    // [{id, name}] of the named people in the photo; empty on Elea, whose library knows the faces.
    Q_PROPERTY(QVariantList people READ people NOTIFY changed)
    // [{id, person, name, suggested, suggestedName, place, drawn, cutAway, geometry}], from left to right, those with a
    // name or a suggestion first: whose face it is, with an empty name for somebody nobody named, and who else the
    // server thinks it may be, which comes with the details. place is in parts of the picture shown, drawn whether a
    // user put the frame there, and geometry that of the asset, so the list differs whenever a picture of a face does.
    // Those with a name that a crop cut away come last, the others it cut away are left out. Empty on Immich.
    Q_PROPERTY(QVariantList faces READ faces NOTIFY facesChanged)
    // Which picture the places are in, to be handed back with a frame; empty for the photo as its file is.
    Q_PROPERTY(QString geometry READ geometry NOTIFY geometryChanged)
    // Whether a frame can be drawn or moved; not while the server has still to draw the picture.
    Q_PROPERTY(bool takesFrames READ takesFrames NOTIFY changed)
    // Of an edit made on Elea; whether what it shows is drawn already, and whether only a later version can edit it on.
    Q_PROPERTY(Edit edit READ edit NOTIFY changed)
    Q_PROPERTY(bool editShown READ isEditShown NOTIFY changed)
    Q_PROPERTY(bool editedLater READ isEditedLater NOTIFY changed)
    // Which part of a trimmed video shows, and what there is to say of its file; empty for a whole one.
    Q_PROPERTY(QString trim READ trim NOTIFY changed)
    Q_PROPERTY(QString trimNote READ trimNote NOTIFY changed)
    // As PhotoLibrary::contents() has them.
    Q_PROPERTY(QVariant contents READ contents NOTIFY changed)
    // {stars, keywords}, 0 stars for none; undefined where that is not known.
    Q_PROPERTY(QVariant labels READ labels NOTIFY changed)

public:
    enum class Status { None, Loading, Ready, Failed };
    Q_ENUM(Status)

    enum class Edit { NoEdit, Drawn, Pending, NotDrawn };
    Q_ENUM(Edit)

    explicit AssetInfo(QObject *parent = nullptr);

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    qint64 key() const;
    void setKey(qint64 key);
    QString album() const;
    void setAlbum(const QString &album);
    bool detailed() const;
    void setDetailed(bool detailed);
    Status status() const;
    PhotoLibrary::Problem problem() const;
    QString fileName() const;
    QString format() const;
    QString dimensions() const;
    QString megapixels() const;
    QString fileSize() const;
    QString caption() const;
    QString camera() const;
    QString lens() const;
    QString aperture() const;
    QString exposure() const;
    QString iso() const;
    QString focalLength() const;
    QString location() const;
    QGeoCoordinate coordinate() const;
    QString coordinates() const;
    QString correctedTime() const;
    QString correctedLocation() const;
    QUrl mapUrl() const;
    QString libraryName() const;
    QString contributor() const;
    QString addedToAlbum() const;
    bool isAlbumOnly() const;
    bool isUndated() const;
    QVariantList people() const;
    QVariantList faces() const;
    QString geometry() const;
    bool takesFrames() const;
    Edit edit() const;
    bool isEditShown() const;
    bool isEditedLater() const;
    QString trim() const;
    QString trimNote() const;
    QVariant contents() const;
    QVariant labels() const;

    // Such as "48,7758° N, 9,1829° O"; empty when it is not valid.
    Q_INVOKABLE static QString coordinatesText(const QGeoCoordinate &coordinate);
    // That a time was corrected, and what the file says when it has one.
    static QString timeCorrection(const std::optional<elea::bridge::Moment> &original);

    // Shows what the library returned; fetching ends here.
    void setResult(const elea::bridge::DetailsResult &result);
    void setOrigin(const elea::bridge::Origin &origin);
    void setAlbumEntry(const elea::bridge::AlbumEntry &entry);
    void setFaces(const elea::bridge::PhotoFaces &faces);
    void setEdit(const elea::bridge::EditSummary &edit);
    void setTrimming(const elea::bridge::Trimming &trimming);
    void setContents(const elea::bridge::PhotoContents &contents);
    void setLabels(const elea::bridge::PhotoLabels &labels);

signals:
    void libraryChanged();
    void keyChanged();
    void albumChanged();
    void detailedChanged();
    void changed();
    // Only when they differ, so what shows them is not made anew by every change of the library.
    void facesChanged();
    void geometryChanged();

private:
    void fetch();
    void readLocal();
    void clear(Status status);
    void updateFaces();
    // In pixels, width first; 0 when unknown.
    std::pair<quint32, quint32> size() const;

    QPointer<PhotoLibrary> m_library;
    qint64 m_key = -1;
    QString m_album;
    bool m_detailed = true;
    // Skips answers to requests that were overtaken while they ran.
    quint64 m_generation = 0;
    QTimer m_delay;
    Status m_status = Status::None;
    PhotoLibrary::Problem m_problem = PhotoLibrary::Problem::None;
    elea::bridge::Details m_details{};
    elea::bridge::Origin m_origin{};
    elea::bridge::AlbumEntry m_entry{};
    elea::bridge::PhotoFaces m_found{};
    elea::bridge::EditSummary m_edit{};
    elea::bridge::Trimming m_trimming{};
    elea::bridge::PhotoContents m_contents{};
    elea::bridge::PhotoLabels m_labels{};
    QVariantList m_faces;
};
