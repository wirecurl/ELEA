#pragma once

#include <QObject>
#include <QStringList>
#include <QtQml/qqmlregistration.h>

// What can be added to the keywords of a photo after what is typed.
class KeywordOffer : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // Those of all photos, the usual ones first, and those of the photo.
    Q_PROPERTY(QStringList used READ used WRITE setUsed NOTIFY changed)
    Q_PROPERTY(QStringList taken READ taken WRITE setTaken NOTIFY changed)
    Q_PROPERTY(QString typed READ typed WRITE setTyped NOTIFY changed)
    // A few of those other photos have, one typed in full first.
    Q_PROPERTY(QStringList known READ known NOTIFY changed)
    // What was typed, where no photo has it yet; else empty.
    Q_PROPERTY(QString fresh READ fresh NOTIFY changed)
    // What was typed in full, as other photos spell it if any has it; empty while there is nothing to add.
    Q_PROPERTY(QString whole READ whole NOTIFY changed)

public:
    explicit KeywordOffer(QObject *parent = nullptr);

    QStringList used() const;
    void setUsed(const QStringList &used);
    QStringList taken() const;
    void setTaken(const QStringList &taken);
    QString typed() const;
    void setTyped(const QString &typed);
    QStringList known() const;
    QString fresh() const;
    QString whole() const;

signals:
    void changed();

private:
    void update();

    QStringList m_used;
    QStringList m_taken;
    QString m_typed;
    QStringList m_known;
    QString m_fresh;
    QString m_whole;
};
