#include "recognition.h"

#include <QLocale>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

#include <memory>

using namespace Qt::StringLiterals;

namespace {

using elea::bridge::CollectionProgress;
using elea::bridge::CollectionsState;
using elea::bridge::ErrorKind;
using State = elea::bridge::RecognitionState;
using Emptiness = Recognition::Emptiness;

CollectionProgress progress(elea::bridge::Recognition contents, elea::bridge::Recognition codes)
{
    return {ErrorKind::None, {}, true, contents, codes};
}

const elea::bridge::Recognition kDone{State::Complete, 12'000, 12'000};
const elea::bridge::Recognition kHalf{State::Working, 1'500, 12'000};

CollectionProgress refused(ErrorKind error)
{
    return {error, rust::String("no"), false, kDone, kDone};
}

} // namespace

class TestRecognition : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QLocale::setDefault(QLocale(QLocale::English, QLocale::UnitedKingdom));
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        // What it reads itself comes before what a test says.
        QTRY_COMPARE(m_library->collectionsState(), PhotoLibrary::Collections::Known);
        m_library->setCollections({CollectionsState::Known, true, true, {}});
        m_recognition = std::make_unique<Recognition>();
        m_recognition->setLibrary(m_library.get());
    }

    void cleanup()
    {
        m_recognition.reset();
        m_library.reset();
    }

    void saysOnceWhatHoldsForAll()
    {
        m_recognition->setProgress(progress(kHalf, kHalf));
        QCOMPARE(m_recognition->notes(), QStringList{u"1,500 of 12,000 photos looked at so far."_s});
        QVERIFY(m_recognition->isUnfinished());
        m_recognition->setProgress(progress(kDone, kDone));
        QCOMPARE(m_recognition->notes(), QStringList());
        QVERIFY(!m_recognition->isUnfinished());
    }

    void namesWhatANoteIsAbout()
    {
        m_recognition->setProgress(progress({State::Off, 0, 9}, kHalf));
        const QStringList notes = m_recognition->notes();
        QCOMPARE(notes.size(), 2);
        QVERIFY(notes[0].startsWith(u"Documents, receipts, handwriting and illustrations: Smart search is off"_s));
        QCOMPARE(notes[1], u"QR codes: 1,500 of 12,000 photos looked at so far."_s);
        m_recognition->setProgress(progress(kDone, {State::Unavailable, 0, 9}));
        QCOMPARE(m_recognition->notes(), QStringList{u"QR codes: The server cannot recognise anything at the moment."_s});
        QVERIFY(m_recognition->isUnfinished());
    }

    void ofOneCollectionItSaysOnlyWhatIsAboutThat()
    {
        m_recognition->setProgress(progress(kDone, {State::ModelMissing, 0, 9}));
        m_recognition->setCollection(u"receipts"_s);
        QCOMPARE(m_recognition->notes(), QStringList());
        QCOMPARE(m_recognition->emptiness(), Emptiness::Certain);
        m_recognition->setCollection(u"qrCodes"_s);
        QCOMPARE(m_recognition->notes(),
                 QStringList{u"The server does not have the model for this yet. It goes on once it is there."_s});
        QCOMPARE(m_recognition->emptiness(), Emptiness::SoFar);
        m_recognition->setCollection(u"selfies"_s);
        QCOMPARE(m_recognition->notes(), QStringList());
        QVERIFY(!m_recognition->isUnfinished());
        QCOMPARE(m_recognition->emptiness(), Emptiness::Certain);
    }

    void nothingIsEmptyBeforeThatIsCertain()
    {
        m_recognition->setCollection(u"documents"_s);
        QCOMPARE(m_recognition->emptiness(), Emptiness::Asking);
        m_library->setCollections({CollectionsState::Known, true, false, {}});
        QCOMPARE(m_recognition->emptiness(), Emptiness::Fetching);
        m_recognition->setProgress(progress(kDone, kDone));
        QCOMPARE(m_recognition->emptiness(), Emptiness::Fetching);
        m_library->setCollections({CollectionsState::Incomplete, true, true, {}});
        QCOMPARE(m_recognition->emptiness(), Emptiness::Fetching);
        QSignalSpy changed(m_recognition.get(), &Recognition::changed);
        m_library->setCollections({CollectionsState::Known, true, true, {}});
        QCOMPARE(changed.count(), 1);
        QCOMPARE(m_recognition->emptiness(), Emptiness::Certain);
    }

    void aServerThatRecognisesNothingHasNothingToSay()
    {
        m_recognition->setCollection(u"documents"_s);
        m_recognition->setProgress({ErrorKind::None, {}, false, kHalf, kHalf});
        QCOMPARE(m_recognition->notes(), QStringList());
        QVERIFY(!m_recognition->isUnfinished());
        QCOMPARE(m_recognition->emptiness(), Emptiness::Certain);
    }

    void keepsWhatTheServerSaidLast()
    {
        m_recognition->setCollection(u"documents"_s);
        m_recognition->setProgress(refused(ErrorKind::Offline));
        QCOMPARE(m_recognition->emptiness(), Emptiness::SoFar);
        QCOMPARE(m_recognition->notes(), QStringList());
        m_recognition->setProgress(refused(ErrorKind::Other));
        QCOMPARE(m_recognition->notes(), QStringList{u"How many photos were looked at could not be loaded."_s});
        m_recognition->setProgress(progress(kHalf, kHalf));
        m_recognition->setProgress(refused(ErrorKind::Offline));
        QCOMPARE(m_recognition->notes(), QStringList{u"1,500 of 12,000 photos looked at so far."_s});
        m_library->setLibraryFilter(PhotoLibrary::LibraryFilter::Shared);
        QCOMPARE(m_recognition->notes(), QStringList());
        QCOMPARE(m_recognition->emptiness(), Emptiness::Asking);
    }

    void asksOnlyWhileItIsLookedAt()
    {
        QSignalSpy changed(m_recognition.get(), &Recognition::changed);
        m_recognition->setCollection(u"selfies"_s);
        m_recognition->setActive(true);
        changed.clear();
        QTest::qWait(100);
        QCOMPARE(changed.count(), 0);
        m_recognition->setCollection(u"documents"_s);
        changed.clear();
        // Nobody is signed in, so there is no answer.
        QTRY_COMPARE(changed.count(), 1);
        QCOMPARE(m_recognition->notes(), QStringList{u"How many photos were looked at could not be loaded."_s});
    }

private:
    const QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<Recognition> m_recognition;
};

QTEST_GUILESS_MAIN(TestRecognition)
#include "tst_recognition.moc"
