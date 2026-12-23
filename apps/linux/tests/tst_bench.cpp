#include <QProcess>
#include <QProcessEnvironment>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

class TestBench : public QObject
{
    Q_OBJECT

private slots:
    void endsWithAMessageWhenNobodyIsSignedIn()
    {
        const QTemporaryDir home;
        QVERIFY(home.isValid());
        QProcessEnvironment environment = QProcessEnvironment::systemEnvironment();
        for (const QString &name : {u"HOME"_s, u"XDG_DATA_HOME"_s, u"XDG_CACHE_HOME"_s, u"XDG_CONFIG_HOME"_s})
            environment.insert(name, home.path());

        QProcess elea;
        elea.setProcessEnvironment(environment);
        elea.start(QStringLiteral(ELEA_BINARY), {u"--bench"_s});
        const bool ended = elea.waitForFinished(20'000);
        if (!ended)
            elea.kill();
        QVERIFY2(ended, "still running");
        QCOMPARE(elea.exitStatus(), QProcess::NormalExit);
        QCOMPARE(elea.exitCode(), 1);
        const QByteArray message = elea.readAllStandardError();
        QVERIFY2(message.contains("Nobody is signed in"), message.constData());
    }
};

QTEST_GUILESS_MAIN(TestBench)
#include "tst_bench.moc"
