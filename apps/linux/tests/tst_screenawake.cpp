#include "screenawake.h"

#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusContext>
#include <QDBusMessage>
#include <QDBusServiceWatcher>
#include <QElapsedTimer>
#include <QFile>
#include <QProcess>
#include <QTemporaryDir>
#include <QTest>

#include <memory>

using namespace Qt::StringLiterals;

namespace {

constexpr auto kService = "org.freedesktop.ScreenSaver"_L1;
constexpr auto kPath = "/org/freedesktop/ScreenSaver"_L1;
// Run with it, the test only keeps the screen on, until it is killed.
constexpr auto kHoldOption = "--hold"_L1;

// What a desktop does: it lets go of what an app holds once the app is gone.
class Desktop : public QObject, protected QDBusContext
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.freedesktop.ScreenSaver")

public:
    enum class Answer { Right, Late, Never, Refusal };

    explicit Desktop(const QDBusConnection &bus)
        : m_bus(bus)
    {
        m_apps.setConnection(bus);
        m_apps.setWatchMode(QDBusServiceWatcher::WatchForUnregistration);
        connect(&m_apps, &QDBusServiceWatcher::serviceUnregistered, this,
                [this](const QString &app) { holds.removeIf([&app](auto hold) { return hold.value() == app; }); });
    }

    void answerLate()
    {
        for (const QDBusMessage &question : std::as_const(m_open))
            m_bus.send(question.createReply(hold(question.service())));
        m_open.clear();
    }

    Answer answer = Answer::Right;
    int asked = 0;
    QStringList said;
    // By their cookie, which app holds the screen on.
    QHash<uint, QString> holds;

public slots:
    uint Inhibit(const QString &app, const QString &reason)
    {
        ++asked;
        said = {app, reason};
        switch (answer) {
        case Answer::Right:
            return hold(message().service());
        case Answer::Refusal:
            sendErrorReply(QDBusError::AccessDenied, u"no"_s);
            return 0;
        case Answer::Late:
            m_open.append(message());
            [[fallthrough]];
        case Answer::Never:
            setDelayedReply(true);
            return 0;
        }
        return 0;
    }

    void UnInhibit(uint cookie) { holds.remove(cookie); }

private:
    uint hold(const QString &app)
    {
        m_apps.addWatchedService(app);
        holds.insert(++m_last, app);
        return m_last;
    }

    QDBusConnection m_bus;
    QDBusServiceWatcher m_apps;
    QList<QDBusMessage> m_open;
    uint m_last = 40;
};

} // namespace

class TestScreenAwake : public QObject
{
    Q_OBJECT

private slots:
    // The session bus of this process is one of its own, never that of the user.
    void initTestCase()
    {
        QVERIFY(m_directory.isValid());
        QFile config(m_directory.filePath(u"bus.conf"_s));
        QVERIFY(config.open(QIODevice::WriteOnly));
        config.write(R"(<busconfig>
            <type>session</type>
            <listen>unix:dir=)" + m_directory.path().toUtf8() + R"(</listen>
            <auth>EXTERNAL</auth>
            <policy context="default">
                <allow send_destination="*" eavesdrop="true"/>
                <allow eavesdrop="true"/>
                <allow own="*"/>
            </policy>
        </busconfig>)");
        config.close();
        m_daemon.start(u"dbus-daemon"_s, {u"--nofork"_s, u"--print-address"_s, u"--config-file="_s + config.fileName()});
        QVERIFY2(m_daemon.waitForStarted(), "dbus-daemon is needed");
        QVERIFY(m_daemon.waitForReadyRead());
        const QByteArray address = m_daemon.readLine().trimmed();
        QVERIFY(address.contains(m_directory.path().toUtf8()));
        qputenv("DBUS_SESSION_BUS_ADDRESS", address);
        QVERIFY(QDBusConnection::sessionBus().isConnected());
        m_bus = std::make_unique<QDBusConnection>(QDBusConnection::connectToBus(QString::fromUtf8(address), u"desktop"_s));
        QVERIFY(m_bus->isConnected());
    }

    void init()
    {
        m_desktop = std::make_unique<Desktop>(*m_bus);
        QVERIFY(m_bus->registerObject(kPath, m_desktop.get(), QDBusConnection::ExportAllSlots));
        QVERIFY(m_bus->registerService(kService));
    }

    void cleanup()
    {
        m_bus->unregisterService(kService);
        m_bus->unregisterObject(kPath);
        m_desktop.reset();
    }

    void cleanupTestCase()
    {
        m_bus.reset();
        QDBusConnection::disconnectFromBus(u"desktop"_s);
        m_daemon.kill();
        m_daemon.waitForFinished();
    }

    void holdsTheScreenOnWhileActive()
    {
        ScreenAwake awake;
        awake.setProperty("reason", u"Slideshow"_s);
        QTest::qWait(50);
        QCOMPARE(m_desktop->asked, 0);
        awake.setActive(true);
        QTRY_COMPARE(m_desktop->holds.size(), 1);
        QCOMPARE(m_desktop->said.last(), u"Slideshow"_s);
        awake.setActive(true);
        awake.setActive(false);
        QTRY_VERIFY(m_desktop->holds.isEmpty());
        awake.setActive(true);
        QTRY_COMPARE(m_desktop->holds.size(), 1);
        QCOMPARE(m_desktop->asked, 2);
    }

    void letsGoWhenItIsDestroyed()
    {
        auto awake = std::make_unique<ScreenAwake>();
        awake->setActive(true);
        QTRY_COMPARE(m_desktop->holds.size(), 1);
        awake.reset();
        QTRY_VERIFY(m_desktop->holds.isEmpty());
    }

    void letsGoOfWhatIsGrantedTooLate_data()
    {
        QTest::addColumn<bool>("destroyed");
        QTest::newRow("paused") << false;
        QTest::newRow("closed") << true;
    }

    void letsGoOfWhatIsGrantedTooLate()
    {
        QFETCH(const bool, destroyed);
        m_desktop->answer = Desktop::Answer::Late;
        auto awake = std::make_unique<ScreenAwake>();
        awake->setActive(true);
        QTRY_COMPARE(m_desktop->asked, 1);
        if (destroyed)
            awake.reset();
        else
            awake->setActive(false);
        m_desktop->answerLate();
        QCOMPARE(m_desktop->holds.size(), 1);
        QTRY_VERIFY(m_desktop->holds.isEmpty());
    }

    void onlyTheLastOfQuickChangesHolds()
    {
        m_desktop->answer = Desktop::Answer::Late;
        ScreenAwake awake;
        for (const bool active : {true, false, true, false, true})
            awake.setActive(active);
        QTRY_COMPARE(m_desktop->asked, 3);
        m_desktop->answerLate();
        QCOMPARE(m_desktop->holds.size(), 3);
        QTRY_COMPARE(m_desktop->holds.size(), 1);
        QVERIFY(m_desktop->holds.contains(43));
    }

    void getsAlongWithoutAnAnswer_data()
    {
        QTest::addColumn<bool>("there");
        QTest::addColumn<int>("answer");
        QTest::newRow("no service") << false << int(Desktop::Answer::Right);
        QTest::newRow("refused") << true << int(Desktop::Answer::Refusal);
        QTest::newRow("no answer") << true << int(Desktop::Answer::Never);
    }

    void getsAlongWithoutAnAnswer()
    {
        QFETCH(const bool, there);
        QFETCH(const int, answer);
        if (!there)
            m_bus->unregisterService(kService);
        m_desktop->answer = Desktop::Answer(answer);
        QElapsedTimer since;
        since.start();
        ScreenAwake awake;
        awake.setActive(true);
        // The interface does not wait for the desktop.
        QVERIFY(since.elapsed() < 500);
        QTest::qWait(100);
        QVERIFY(awake.active());
        awake.setActive(false);
        QTest::qWait(50);
        QVERIFY(m_desktop->holds.isEmpty());
        QCOMPARE(m_desktop->asked, there ? 1 : 0);
    }

    void nothingIsHeldAfterAKill()
    {
        QProcess app;
        app.start(QCoreApplication::applicationFilePath(), {kHoldOption});
        QTRY_COMPARE(m_desktop->holds.size(), 1);
        app.kill();
        QVERIFY(app.waitForFinished());
        QTRY_VERIFY(m_desktop->holds.isEmpty());
    }

private:
    QTemporaryDir m_directory;
    QProcess m_daemon;
    std::unique_ptr<QDBusConnection> m_bus;
    std::unique_ptr<Desktop> m_desktop;
};

int main(int argc, char *argv[])
{
    QCoreApplication app(argc, argv);
    if (app.arguments().contains(kHoldOption)) {
        ScreenAwake awake;
        awake.setActive(true);
        return app.exec();
    }
    TestScreenAwake test;
    return QTest::qExec(&test, argc, argv);
}
#include "tst_screenawake.moc"
