#pragma once

#include <QBuffer>
#include <QImage>
#include <QTcpServer>
#include <QTcpSocket>

// Serves the same tile for every path.
class TileServer : public QTcpServer
{
    Q_OBJECT

public:
    TileServer()
    {
        QImage image(256, 256, QImage::Format_RGB32);
        image.fill(color());
        QBuffer buffer(&m_png);
        buffer.open(QIODevice::WriteOnly);
        image.save(&buffer, "PNG");
        connect(this, &QTcpServer::newConnection, this, [this] {
            while (QTcpSocket *socket = nextPendingConnection())
                connect(socket, &QTcpSocket::readyRead, socket, [this, socket] { answer(socket); });
        });
        listen(QHostAddress::LocalHost);
    }

    static QColor color() { return Qt::darkGreen; }
    QString url() const { return QStringLiteral("http://127.0.0.1:%1/secret/tiles/").arg(serverPort()); }

signals:
    void asked(const QString &path);

private:
    void answer(QTcpSocket *socket)
    {
        while (socket->canReadLine()) {
            const QByteArray line = socket->readLine();
            if (line.startsWith("GET "))
                emit asked(QString::fromLatin1(line.split(' ').at(1)));
            if (line == "\r\n")
                socket->write("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: "
                              + QByteArray::number(m_png.size()) + "\r\n\r\n" + m_png);
        }
    }

    QByteArray m_png;
};
