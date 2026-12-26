#pragma once

#include <QColor>
#include <QObject>
#include <QPointer>
#include <QQuickTextDocument>
#include <QString>
#include <QUrl>
#include <QtQml/qqmlregistration.h>

#include <memory>

// What a QR code says and where it leads. Whoever made the code chose it, so all of it shows before anything is opened,
// and nothing but a page ever is.
class CodeText : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // As it is in the code.
    Q_PROPERTY(QString code READ code WRITE setCode NOTIFY codeChanged)
    // Whether it leads to a page over http or https.
    Q_PROPERTY(bool leads READ leads NOTIFY codeChanged)
    // The site of the page, with foreign letters in a form that cannot pass for others.
    Q_PROPERTY(QString host READ host NOTIFY codeChanged)
    // Whether the host has letters of other alphabets.
    Q_PROPERTY(bool foreign READ isForeign NOTIFY codeChanged)
    // The whole address as it is opened, or the text with numbers for characters that would not show.
    Q_PROPERTY(QString shown READ shown NOTIFY codeChanged)
    // What `shown` is in. The host in it takes on the color `strong`, and such numbers stand on `mark`.
    Q_PROPERTY(QQuickTextDocument *document READ document WRITE setDocument NOTIFY documentChanged)
    Q_PROPERTY(QColor strong READ strong WRITE setStrong NOTIFY colorsChanged)
    Q_PROPERTY(QColor mark READ mark WRITE setMark NOTIFY colorsChanged)

public:
    explicit CodeText(QObject *parent = nullptr);
    ~CodeText() override;

    QString code() const;
    void setCode(const QString &code);
    bool leads() const;
    QString host() const;
    bool isForeign() const;
    QString shown() const;
    QQuickTextDocument *document() const;
    void setDocument(QQuickTextDocument *document);
    QColor strong() const;
    void setStrong(const QColor &strong);
    QColor mark() const;
    void setMark(const QColor &mark);

    // The address as it is shown, or the text as it is in the code.
    Q_INVOKABLE void copy() const;
    // Only once the user asked for it.
    Q_INVOKABLE void open() const;

signals:
    void codeChanged();
    void documentChanged();
    void colorsChanged();

private:
    class Marks;

    QString m_code;
    // Invalid unless it leads to a page.
    QUrl m_address;
    QString m_host;
    bool m_foreign = false;
    QString m_shown;
    QPointer<QQuickTextDocument> m_document;
    std::unique_ptr<Marks> m_marks;
};
