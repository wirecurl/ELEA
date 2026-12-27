#include "foreigntext.h"

#include <QKeySequence>
#include <QNetworkAccessManager>
#include <QNetworkRequest>
#include <QQmlEngine>
#include <QQmlNetworkAccessManagerFactory>

// In no header of Qt, but documented with QKeySequence to be declared like this.
Q_GUI_EXPORT void qt_set_sequence_auto_mnemonic(bool enabled);

namespace {

class NoNetwork : public QNetworkAccessManager
{
public:
    using QNetworkAccessManager::QNetworkAccessManager;

protected:
    // A request to nowhere fails as any other does.
    QNetworkReply *createRequest(Operation, const QNetworkRequest &, QIODevice *) override
    {
        return QNetworkAccessManager::createRequest(GetOperation, QNetworkRequest(), nullptr);
    }
};

// Asked from the threads that load as well.
class NoNetworkFactory : public QQmlNetworkAccessManagerFactory
{
public:
    QNetworkAccessManager *create(QObject *parent) override { return new NoNetwork(parent); }
};

} // namespace

void guardAgainstForeignText(QQmlEngine &engine)
{
    static NoNetworkFactory factory;
    engine.setNetworkAccessManagerFactory(&factory);
    qt_set_sequence_auto_mnemonic(false);
}
