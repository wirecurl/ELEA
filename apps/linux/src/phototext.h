#pragma once

#include "photolibrary.h"

#include <QPointer>
#include <QQuickItem>
#include <QTimer>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

#include <deque>
#include <memory>
#include <optional>

// The text in a photo, to be selected and copied like any other, with its links to open, and where its QR codes are.
// It takes the pointer only where there are letters, so the photo around them moves and zooms as ever. What is where is
// up to the library; whoever shows it draws it.
class PhotoText : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(PhotoLibrary *library READ library WRITE setLibrary NOTIFY libraryChanged)
    // Asked for a moment after it is set, so not for what is only passed by; negative for none.
    Q_PROPERTY(qint64 key READ key WRITE setKey NOTIFY readingChanged)
    // A search text whose words are looked for in it.
    Q_PROPERTY(QString find READ find WRITE setFind NOTIFY readingChanged)
    // Whether the photo shows as it was before it was edited.
    Q_PROPERTY(bool original READ original WRITE setOriginal NOTIFY readingChanged)
    // Where the photo is.
    Q_PROPERTY(QRectF photo READ photo WRITE setPhoto NOTIFY photoChanged)
    // Whether the letters can be selected and the links opened; otherwise the pointer finds nothing here.
    Q_PROPERTY(bool readable READ readable WRITE setReadable NOTIFY readableChanged)
    // Whether the photo has any text, be it only without its edit or with it.
    Q_PROPERTY(bool there READ there NOTIFY textChanged)
    Q_PROPERTY(QString text READ text NOTIFY textChanged)
    // The same for QR codes.
    Q_PROPERTY(bool hasCodes READ hasCodes NOTIFY textChanged)
    // Each is {x, y, width, height, turn}: a rectangle before it is turned around its middle by so many degrees, in
    // parts of the width of the photo.
    Q_PROPERTY(QVariantList lines READ lines NOTIFY placed)
    // The words that were looked for.
    Q_PROPERTY(QVariantList found READ found NOTIFY placed)
    // With `text` and `address` as well.
    Q_PROPERTY(QVariantList links READ links NOTIFY placed)
    // With `text` as well, all of it.
    Q_PROPERTY(QVariantList codes READ codes NOTIFY placed)
    Q_PROPERTY(QVariantList selected READ selected NOTIFY selectedChanged)
    Q_PROPERTY(bool hasSelection READ hasSelection NOTIFY selectedChanged)

public:
    using Lines = rust::Vec<elea::bridge::TextLine>;
    using Codes = rust::Vec<elea::bridge::PhotoCode>;

    explicit PhotoText(QQuickItem *parent = nullptr);
    ~PhotoText() override;

    PhotoLibrary *library() const;
    void setLibrary(PhotoLibrary *library);
    qint64 key() const;
    void setKey(qint64 key);
    QString find() const;
    void setFind(const QString &find);
    bool original() const;
    void setOriginal(bool original);
    QRectF photo() const;
    void setPhoto(const QRectF &photo);
    bool readable() const;
    void setReadable(bool readable);
    bool there() const;
    QString text() const;
    bool hasCodes() const;
    QVariantList lines() const;
    QVariantList found() const;
    QVariantList links() const;
    QVariantList codes() const;
    QVariantList selected() const;
    bool hasSelection() const;

    // Takes this as what is written in what is shown now instead of asking for it; without the codes they are as
    // before.
    void setLines(const Lines &lines, const std::optional<Codes> &codes = Codes());

    Q_INVOKABLE void selectAll();
    Q_INVOKABLE void clearSelection();
    Q_INVOKABLE void copySelected() const;
    Q_INVOKABLE void copyAll() const;
    // A page as it is, and an address for e-mail or a number without what makes a link of it.
    Q_INVOKABLE static void copyAddress(const QString &address);
    // Opens a page, a message or a call, and nothing else.
    Q_INVOKABLE static void open(const QString &address);

    // Where the link at the point leads; empty for none.
    Q_INVOKABLE QString linkAt(const QPointF &point) const;
    // Whether there are letters at the point.
    bool contains(const QPointF &point) const override;

signals:
    void libraryChanged();
    void readingChanged();
    void photoChanged();
    void readableChanged();
    void textChanged();
    void placed();
    void selectedChanged();
    // A right click on the letters, on the link that leads to `address` or on none.
    void menuRequested(QPointF position, const QString &address);

protected:
    void mousePressEvent(QMouseEvent *event) override;
    void mouseMoveEvent(QMouseEvent *event) override;
    void mouseReleaseEvent(QMouseEvent *event) override;
    void mouseDoubleClickEvent(QMouseEvent *event) override;
    void mouseUngrabEvent() override;

private:
    struct Sheet;
    // What the text depends on.
    struct Reading
    {
        qint64 key = -1;
        QString find;
        bool original = false;
        bool operator==(const Reading &) const = default;
    };
    // What there is of either; null where it could not be had.
    struct Written
    {
        std::shared_ptr<Sheet> sheet;
        std::shared_ptr<const Codes> codes;
    };
    struct Entry
    {
        Reading reading;
        Written written;
        // The library changed since, or a part could not be had, so it is asked for again.
        bool stale;
    };

    static std::shared_ptr<Sheet> sheetOf(const Lines &lines, const QFont &font);
    void read(const Reading &reading);
    void look();
    void fetch();
    void take(const Written &written);
    void forget();
    void lay();
    void updateSelected();
    QPointF spotAt(const QPointF &point) const;
    qreal slack() const;

    QPointer<PhotoLibrary> m_library;
    Reading m_reading;
    QRectF m_photo;
    bool m_readable = false;
    // Of the photos looked at last, for the way back to them.
    std::deque<Entry> m_shelf;
    // What shows; null until it is there.
    std::shared_ptr<Sheet> m_sheet;
    std::shared_ptr<const Codes> m_codesRead;
    QVariantList m_lines;
    QVariantList m_found;
    QVariantList m_links;
    QVariantList m_codes;
    QVariantList m_selected;
    QTimer m_delay;
    // Answers to what was asked before are dropped.
    quint64 m_generation = 0;

    // Presses at the same place, one shortly after the other.
    int m_presses = 0;
    ulong m_pressedAt = 0;
    QPointF m_pressPosition;
    QString m_pressedLink;
    bool m_dragging = false;
};
