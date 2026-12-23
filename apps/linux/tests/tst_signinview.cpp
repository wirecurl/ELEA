#include "photolibrary.h"

#include <QDesktopServices>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTemporaryDir>
#include <QTest>
#include <QUrlQuery>
#include <QtQml/QQmlExtensionPlugin>

#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

// Answers the request that starts a sign-in through the browser as an Elea server without a public URL does, and
// keeps what the app sent.
class StartServer : public QObject
{
public:
    bool listen()
    {
        connect(&m_server, &QTcpServer::newConnection, this, [this] {
            while (QTcpSocket *socket = m_server.nextPendingConnection())
                connect(socket, &QTcpSocket::readyRead, socket, [this, socket] { read(socket); });
        });
        return m_server.listen(QHostAddress::LocalHost);
    }

    QString url() const { return u"http://127.0.0.1:%1"_s.arg(m_server.serverPort()); }
    QJsonObject started() const { return m_started; }

private:
    void read(QTcpSocket *socket)
    {
        QByteArray &buffer = m_buffers[socket];
        buffer += socket->readAll();
        const qsizetype end = buffer.indexOf("\r\n\r\n");
        if (end < 0)
            return;
        qsizetype length = 0;
        for (const QByteArray &line : buffer.first(end).split('\n')) {
            if (line.toLower().startsWith("content-length:"))
                length = line.mid(15).trimmed().toLongLong();
        }
        if (buffer.size() < end + 4 + length)
            return;
        m_started = QJsonDocument::fromJson(buffer.mid(end + 4, length)).object();
        const QByteArray body = R"({"url":"app-sign-in?request=abc"})";
        socket->write("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: "
                      + QByteArray::number(body.size()) + "\r\n\r\n" + body);
        socket->disconnectFromHost();
        m_buffers.remove(socket);
    }

    QTcpServer m_server;
    QHash<QTcpSocket *, QByteArray> m_buffers;
    QJsonObject m_started;
};

// What a browser gets for `url`: the status line and the page.
QByteArray browse(const QUrl &url)
{
    QTcpSocket socket;
    socket.connectToHost(QHostAddress::LocalHost, quint16(url.port()));
    if (!socket.waitForConnected(5000))
        return {};
    socket.write("GET " + url.toEncoded(QUrl::RemoveScheme | QUrl::RemoveAuthority)
                 + " HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    QByteArray answer;
    while (socket.state() == QAbstractSocket::ConnectedState && socket.waitForReadyRead(5000))
        answer += socket.readAll();
    return answer + socket.readAll();
}

} // namespace

class TestSignInView : public QObject
{
    Q_OBJECT

public slots:
    void open(const QUrl &url) { m_opened.append(url); }

private slots:
    void initTestCase()
    {
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        // Stands in for the system browser.
        QDesktopServices::setUrlHandler(u"http"_s, this, "open");
    }

    void cleanupTestCase()
    {
        QDesktopServices::unsetUrlHandler(u"http"_s);
        m_view.reset();
        m_window.reset();
        m_library.reset();
    }

    void init()
    {
        m_opened.clear();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(600, 700);
        QQmlComponent component(&m_engine);
        component.setData("import Elea\nSignInView { width: 600; height: 700 }", {});
        m_view.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_view, qPrintable(component.errorString()));
        m_view->setParentItem(m_window->contentItem());
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        if (m_library->signingIn()) {
            m_library->cancelBrowserSignIn();
            QTRY_VERIFY(!m_library->signingIn());
        }
        m_view.reset();
        m_window.reset();
    }

    void needsAServerAddressForTheBrowser()
    {
        QQuickItem *withBrowser = button(u"Sign In with Browser…"_s);
        QVERIFY(withBrowser->isVisible());
        QVERIFY(!withBrowser->isEnabled());
        setServer(u"https://photos.example.com"_s);
        QVERIFY(withBrowser->isEnabled());
    }

    void waitsForTheBrowserUntilCancelled()
    {
        StartServer server;
        QVERIFY(server.listen());
        setServer(server.url());

        click(button(u"Sign In with Browser…"_s));
        QTRY_VERIFY(m_view->property("waiting").toBool());
        const QUrl page(server.url() + u"/app-sign-in?request=abc"_s);
        QCOMPARE(m_library->browserPage(), page);
        QCOMPARE(m_opened, QList<QUrl>{page});
        QVERIFY(!button(u"Sign In with Browser…"_s)->isVisible());
        QVERIFY(!button(u"Connect"_s)->isVisible());
        QCOMPARE(server.started().value(u"platform"_s).toString(), u"linux"_s);
        QVERIFY(!server.started().value(u"deviceName"_s).toString().isEmpty());

        click(button(u"Open Browser Again"_s));
        QCOMPARE(m_opened, (QList<QUrl>{page, page}));

        click(button(u"Cancel"_s));
        QTRY_VERIFY(!m_library->signingIn());
        QVERIFY(!m_view->property("waiting").toBool());
        QVERIFY(button(u"Connect"_s)->isVisible());
        QCOMPARE(m_view->property("problem").toString(), QString());
        QVERIFY(!m_library->signedIn());
    }

    void saysWhenTheBrowserRefused()
    {
        StartServer server;
        QVERIFY(server.listen());
        setServer(server.url());

        click(button(u"Sign In with Browser…"_s));
        QTRY_VERIFY(m_view->property("waiting").toBool());
        QUrl back(server.started().value(u"redirectUri"_s).toString());
        QCOMPARE(back.host(), u"127.0.0.1"_s);
        QUrlQuery query;
        query.addQueryItem(u"error"_s, u"access_denied"_s);
        query.addQueryItem(u"state"_s, server.started().value(u"state"_s).toString());
        back.setQuery(query);

        const QByteArray landed = browse(back);
        QVERIFY2(landed.startsWith("HTTP/1.1 200"), landed.constData());
        QVERIFY(landed.contains("close this tab"));
        QTRY_VERIFY(!m_view->property("waiting").toBool());
        QCOMPARE(m_view->property("problem").toString(), PhotoLibrary::describe(PhotoLibrary::Problem::Cancelled));
        QVERIFY(!m_library->signedIn());
    }

    void saysWhyTheBrowserCouldNotStart()
    {
        setServer(u"not a server"_s);
        click(button(u"Sign In with Browser…"_s));
        QTRY_VERIFY(!m_library->signingIn());
        QCOMPARE(m_view->property("problem").toString(),
                 PhotoLibrary::describe(PhotoLibrary::Problem::InvalidAddress));
        QVERIFY(m_opened.isEmpty());
    }

    void saysThatAnotherServerIsAtTheAddress()
    {
        // Answers a sign-in with a password in a way no server of ours does.
        StartServer server;
        QVERIFY(server.listen());
        m_library->signInElea(server.url(), u"ada"_s, u"a long enough password"_s);
        QTRY_VERIFY(!m_library->signingIn());
        QCOMPARE(m_view->property("problem").toString(),
                 PhotoLibrary::describe(PhotoLibrary::Problem::AnotherServer));
        QVERIFY(!m_library->signedIn());
    }

private:
    // The visible button, or else the hidden one, that says `text`.
    QQuickItem *button(const QString &text) const
    {
        QQuickItem *hidden = nullptr;
        for (QQuickItem *item : m_view->findChildren<QQuickItem *>()) {
            if (item->inherits("QQuickAbstractButton") && item->property("text").toString() == text) {
                if (item->isVisible())
                    return item;
                hidden = item;
            }
        }
        if (!hidden)
            qFatal("No button says %s", qPrintable(text));
        return hidden;
    }

    void setServer(const QString &address) const
    {
        for (QQuickItem *item : m_view->findChildren<QQuickItem *>()) {
            if (item->property("placeholderText").toString() == u"https://photos.example.com"_s) {
                item->setProperty("text", address);
                return;
            }
        }
        qFatal("No server address field");
    }

    void click(QQuickItem *item) const
    {
        QVERIFY(item->isVisible() && item->isEnabled());
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {},
                          item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint());
    }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    QQmlEngine m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_view;
    QList<QUrl> m_opened;
};

QTEST_MAIN(TestSignInView)
#include "tst_signinview.moc"
