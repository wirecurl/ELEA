#pragma once

#include "photoeditor.h"

#include <QAbstractListModel>
#include <QHash>
#include <QImage>
#include <QPointer>
#include <QStringList>
#include <QTimer>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

#include <atomic>
#include <memory>
#include <optional>

// What can be laid on the photo in an editor, each with a picture of that photo in it: nothing, the correction, and the
// built-in looks or a group of the user's presets. All of it is fitted to the photo on the workers.
class EditLooks : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT
    // As for PhotoEditor.
    Q_CLASSINFO("RegisterEnumClassesUnscoped", "false")
    Q_PROPERTY(PhotoEditor *editor READ editor WRITE setEditor NOTIFY editorChanged)
    // Whether the photo only stands for others, each of which is fitted on its own. Then there is no going without a style,
    // and that of the photo itself is not told.
    Q_PROPERTY(bool forMany READ isForMany WRITE setForMany NOTIFY forManyChanged)
    // Whether someone looks at them. Only then they are fitted, as that keeps a processor busy.
    Q_PROPERTY(bool active READ isActive WRITE setActive NOTIFY activeChanged)
    // [{value, label}]: the built-in looks and the groups of presets.
    Q_PROPERTY(QVariantList collections READ collections NOTIFY offersChanged)
    // The value of the one that is listed: that of the photo's preset until another one is chosen.
    Q_PROPERTY(QString collection READ collection WRITE setCollection NOTIFY collectionChanged)
    // The names of the groups there are.
    Q_PROPERTY(QStringList groups READ groups NOTIFY offersChanged)
    Q_PROPERTY(bool hasPresets READ hasPresets NOTIFY offersChanged)
    // How many presets only a later version knows all settings of; they are not listed.
    Q_PROPERTY(int laterPresets READ laterPresets NOTIFY offersChanged)
    // Why they are not fitted; then they are laid on exactly as they are.
    Q_PROPERTY(Problem problem READ problem NOTIFY fitted)
    // What the photo has. The rest is meaningful only when there is a style.
    Q_PROPERTY(bool styled READ isStyled NOTIFY styleChanged)
    // The row of the style; -1 when it is not listed.
    Q_PROPERTY(int row READ row NOTIFY rowChanged)
    Q_PROPERTY(QString styleName READ styleName NOTIFY styleChanged)
    Q_PROPERTY(bool correction READ isCorrection NOTIFY styleChanged)
    // Whether it is laid on as it is instead of fitted to the photo.
    Q_PROPERTY(bool exact READ isExact NOTIFY styleChanged)
    Q_PROPERTY(bool canChangeExact READ canChangeExact NOTIFY fitted)
    Q_PROPERTY(bool canChangeStrength READ canChangeStrength NOTIFY styleChanged)
    // What a preset does not do as its file says, in whole sentences.
    Q_PROPERTY(QStringList notes READ notes NOTIFY styleChanged)
    // Whether light and colour are more than exposure and white balance, so that a preset may leave those out.
    Q_PROPERTY(bool hasMoreThanExposure READ hasMoreThanExposure NOTIFY styleChanged)
    // Whether there is any light and colour to keep.
    Q_PROPERTY(bool savable READ isSavable NOTIFY styleChanged)
    // A preset is on its way to the server.
    Q_PROPERTY(bool saving READ isSaving NOTIFY savingChanged)

public:
    enum class Problem { None, Offline, NotReady, Failed };
    Q_ENUM(Problem)

    enum Role {
        NameRole = Qt::UserRole + 1,
        // Null until it was fitted once.
        PictureRole,
        ChosenRole,
        // Chosen, and laid on as soon as it is fitted.
        AwaitedRole,
        // Whether it can be chosen.
        UsableRole
    };

    explicit EditLooks(QObject *parent = nullptr);
    ~EditLooks() override;

    // What a built-in look is called; its key for one of a later version.
    static QString lookName(const QString &key);
    // The same for any style.
    static QString nameOf(const elea::bridge::StyleName &style);
    static Problem toReason(elea::bridge::FittingProblem problem);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    PhotoEditor *editor() const;
    void setEditor(PhotoEditor *editor);
    bool isForMany() const;
    void setForMany(bool forMany);
    bool isActive() const;
    void setActive(bool active);
    QVariantList collections() const;
    QString collection() const;
    void setCollection(const QString &collection);
    QStringList groups() const;
    bool hasPresets() const;
    int laterPresets() const;
    Problem problem() const;
    bool isStyled() const;
    int row() const;
    QString styleName() const;
    bool isCorrection() const;
    bool isExact() const;
    bool canChangeExact() const;
    bool canChangeStrength() const;
    QStringList notes() const;
    bool hasMoreThanExposure() const;
    bool isSavable() const;
    bool isSaving() const;

    // Lays all of what is in a row on the photo, in the place of what it has.
    Q_INVOKABLE void choose(int row);
    // The style of the photo as it is, or fitted to the photo, as strong as it was.
    Q_INVOKABLE void setExact(bool exact);
    // Keeps light and colour of the photo as a preset, exposure and white balance only if `whole`; without a group for an
    // empty one. Ends in saved or notSaved.
    Q_INVOKABLE void save(const QString &name, const QString &group, bool whole);

signals:
    void editorChanged();
    void forManyChanged();
    void activeChanged();
    void offersChanged();
    void collectionChanged();
    void fitted();
    void styleChanged();
    void rowChanged();
    void savingChanged();
    void saved(const QString &name);
    void notSaved(PhotoLibrary::Problem problem);

private:
    using Ground = rust::Box<elea::bridge::Ground>;
    using Sitting = rust::Box<elea::bridge::Sitting>;
    using Fitting = rust::Box<elea::bridge::Fitting>;
    using Room = rust::Box<elea::bridge::Darkroom>;

    // What is known of an offer on this photo.
    struct Tile
    {
        // It may show the photo as it was a moment ago.
        QImage picture;
        // Null until it is fitted to the photo as it is.
        std::shared_ptr<const Fitting> fitting;
    };

    PhotoLibrary *library() const;
    void reopen();
    void readOffers();
    void readStyle();
    void list();
    void fit();
    void retry();
    void arrive(const QString &id, const std::shared_ptr<const Sitting> &sitting, Tile tile);
    bool isCurrent() const;
    bool lay(const QString &id, qreal strength);
    void await(const QString &id);
    QString chosenId() const;
    void tellAll(const QList<int> &roles);

    QPointer<PhotoEditor> m_editor;
    QPointer<PhotoLibrary> m_library;
    bool m_forMany = false;
    // Whether a style was chosen for the others.
    bool m_picked = false;
    bool m_active = false;
    rust::Vec<elea::bridge::StyleOffer> m_offers;
    int m_laterPresets = 0;
    // What the user opened.
    std::optional<QString> m_opened;
    QString m_collection;
    // The ids of the rows.
    QStringList m_rows;
    elea::bridge::LaidStyle m_style{};
    bool m_hasMoreThanExposure = false;
    bool m_savable = false;
    int m_row = -1;
    QString m_awaited;

    // What the tiles are of.
    std::shared_ptr<const Room> m_room;
    std::shared_ptr<const Ground> m_ground;
    std::shared_ptr<const Sitting> m_sitting;
    QHash<QString, Tile> m_tiles;
    // The settings change several times a second while a slider moves.
    QTimer m_rest;
    // Ends the work on what nobody waits for any more.
    std::shared_ptr<std::atomic_bool> m_stopped;
    bool m_saving = false;
};
