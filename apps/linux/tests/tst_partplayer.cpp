#include "photolibrary.h"

#include <QAudioBufferOutput>
#include <QFile>
#include <QMediaPlayer>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtEndian>

#include <cmath>

using namespace Qt::StringLiterals;

namespace {

constexpr qint64 kWhole = 3000;

// As the library says it, in milliseconds.
VideoExtent extent(quint64 start, quint64 end, const char *made = "")
{
    return VideoExtent(elea::bridge::VideoExtent{start, end, made, made[0] == '\0'});
}

} // namespace

// Silence stands in for the videos, which a player treats the same but for the pictures.
class TestPartPlayer : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        QVERIFY(m_directory.isValid());
        write(u"whole.wav"_s, kWhole);
        write(u"part.wav"_s, 1000);
        // As each version of a video has an address of its own.
        write(u"again.wav"_s, kWhole);
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
    }

    void init()
    {
        QQmlComponent component(&m_engine);
        component.setData("import Elea\nPartPlayer {}", {});
        m_object.reset(component.create());
        m_player = qobject_cast<QMediaPlayer *>(m_object.get());
        QVERIFY2(m_player, qPrintable(component.errorString()));
        // Without any output a player never comes to an end.
        m_player->setAudioBufferOutput(&m_output);
    }

    void playsAllOfAVideoAndStartsAnew()
    {
        QSignalSpy ended(m_player, SIGNAL(ended()));
        play({}, u"part.wav"_s);
        QTRY_COMPARE(length(), 1000);
        QTRY_COMPARE(ended.count(), 1);
        QVERIFY(!m_player->isPlaying());
        call("start");
        QTRY_VERIFY(m_player->isPlaying());
        QTRY_COMPARE(ended.count(), 2);
    }

    void keepsToThePart()
    {
        QSignalSpy ended(m_player, SIGNAL(ended()));
        QSignalSpy moved(m_player, &QMediaPlayer::positionChanged);
        play(extent(1000, 1800), u"whole.wav"_s);
        QCOMPARE(length(), 800);
        QTRY_COMPARE(ended.count(), 1);
        QVERIFY(!m_player->isPlaying());
        QCOMPARE(m_player->position(), 1799);
        for (const QList<QVariant> &position : moved) {
            QVERIFY2(position.first().toLongLong() >= 1000, "nothing before it");
            QVERIFY2(position.first().toLongLong() < 1950, "nothing after it");
        }
        // It ended there, so it begins anew.
        call("start");
        QTRY_VERIFY(m_player->isPlaying());
        QVERIFY(place() < 500);
        QTRY_COMPARE(ended.count(), 2);
    }

    void goesOnlyWhereThePartIs()
    {
        load(extent(1000, 1800), u"whole.wav"_s);
        QCOMPARE(m_player->position(), 1000);
        QCOMPARE(place(), 0);
        seek(300);
        QCOMPARE(m_player->position(), 1300);
        QCOMPARE(place(), 300);
        seek(5000);
        QCOMPARE(m_player->position(), 1800);
        seek(-20);
        QCOMPARE(m_player->position(), 1000);
    }

    void waitsWhereItBeginsUntilItIsStarted()
    {
        load(extent(1000, 1800), u"whole.wav"_s);
        QTest::qWait(100);
        QVERIFY(!m_player->isPlaying());
        QCOMPARE(m_player->position(), 1000);
    }

    void aPartThatIsLongerThanTheVideoEndsWithIt()
    {
        load(extent(1000, 9000), u"whole.wav"_s);
        QCOMPARE(length(), 2000);
    }

    void goesOnAtTheSamePicture_data()
    {
        QTest::addColumn<VideoExtent>("before");
        QTest::addColumn<QString>("beforeFile");
        QTest::addColumn<int>("at");
        QTest::addColumn<VideoExtent>("after");
        QTest::addColumn<QString>("afterFile");
        QTest::addColumn<int>("position");
        const QString whole = u"whole.wav"_s;
        const QString again = u"again.wav"_s;
        const QString part = u"part.wav"_s;
        QTest::newRow("trimmed") << VideoExtent() << whole << 1500 << extent(1000, 2000) << again << 1500;
        QTest::newRow("trimmed away") << VideoExtent() << whole << 300 << extent(1000, 2000) << again << 1000;
        QTest::newRow("made") << extent(1000, 2000) << whole << 400 << extent(1000, 2000, "made") << part << 400;
        QTest::newRow("another part") << extent(1000, 2000, "made") << part << 400 << extent(1300, 2600) << again << 1400;
        QTest::newRow("all of it again") << extent(1000, 2000, "made") << part << 400 << VideoExtent::whole() << again << 1400;
        QTest::newRow("not in the part made") << VideoExtent::whole() << whole << 2500 << extent(1000, 2000, "made") << part << 0;
        QTest::newRow("before the part made") << VideoExtent::whole() << whole << 200 << extent(1000, 2000, "made") << part << 0;
    }

    void goesOnAtTheSamePicture()
    {
        QFETCH(const VideoExtent, before);
        QFETCH(const VideoExtent, after);
        QFETCH(const QString, beforeFile);
        QFETCH(const QString, afterFile);
        QFETCH(const int, at);
        QFETCH(const int, position);
        load(before, beforeFile);
        seek(at);
        for (const bool playing : {false, true}) {
            if (playing)
                call("start");
            call("leave");
            load(after, afterFile);
            QVERIFY2(std::abs(m_player->position() - position) < 200, qPrintable(QString::number(m_player->position())));
            QCOMPARE(m_player->isPlaying(), playing);
            if (!playing) {
                QCOMPARE(m_player->position(), position);
                load(before, beforeFile);
                seek(at);
            }
        }
    }

    // Twice before the first version is there, it is still the place of the one before that counts.
    void remembersThePlaceWhileItLoads()
    {
        load(VideoExtent::whole(), u"whole.wav"_s);
        seek(1500);
        call("leave");
        m_object->setProperty("extent", QVariant::fromValue(extent(1000, 2000)));
        m_player->setSource(url(u"again.wav"_s));
        call("leave");
        load(extent(1000, 2000, "made"), u"part.wav"_s);
        QCOMPARE(m_player->position(), 500);
    }

private:
    void write(const QString &name, qint64 ms)
    {
        constexpr quint32 kRate = 8000;
        const QByteArray silence(kRate * 2 * ms / 1000, '\0');
        const auto number = [](auto value) {
            value = qToLittleEndian(value);
            return QByteArray(reinterpret_cast<const char *>(&value), sizeof(value));
        };
        QFile file(m_directory.filePath(name));
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.write("RIFF" + number(quint32(36 + silence.size())) + "WAVEfmt " + number(quint32(16)) + number(quint16(1))
                   + number(quint16(1)) + number(kRate) + number(quint32(kRate * 2)) + number(quint16(2))
                   + number(quint16(16)) + "data" + number(quint32(silence.size())) + silence);
    }

    QUrl url(const QString &name) const
    {
        return QUrl::fromLocalFile(m_directory.filePath(name));
    }

    void load(const VideoExtent &shown, const QString &name)
    {
        m_object->setProperty("extent", QVariant::fromValue(shown));
        m_player->setSource(url(name));
        QTRY_VERIFY(m_object->property("loaded").toBool());
    }

    void play(const VideoExtent &shown, const QString &name)
    {
        call("start");
        load(shown, name);
        QVERIFY(m_player->isPlaying());
    }

    void call(const char *function) { QVERIFY(QMetaObject::invokeMethod(m_object.get(), function)); }
    void seek(double to) { QVERIFY(QMetaObject::invokeMethod(m_object.get(), "seek", Q_ARG(double, to))); }
    int length() const { return m_object->property("length").toInt(); }
    int place() const { return m_object->property("place").toInt(); }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    QQmlEngine m_engine;
    std::unique_ptr<QObject> m_object;
    QAudioBufferOutput m_output;
    QMediaPlayer *m_player = nullptr;
};

QTEST_MAIN(TestPartPlayer)
#include "tst_partplayer.moc"
