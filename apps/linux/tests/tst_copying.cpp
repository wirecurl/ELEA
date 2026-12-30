#include "copying.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;
using elea::bridge::ErrorKind;

namespace {

elea::bridge::SavedCopies saved(ErrorKind error, std::initializer_list<const char *> files, quint32 missing)
{
    elea::bridge::SavedCopies result{};
    result.error = error;
    for (const char *file : files)
        result.files.push_back(rust::String(file));
    result.missing = missing;
    return result;
}

// The settings of a photo that was only made brighter.
QByteArray bright(int by)
{
    return R"("edit":{"mirrored":false,"quarterTurns":0,"straighten":0,"crop":{"left":0,"top":0,"width":1,"height":1},"adjustments":{"exposure":)"
        + QByteArray::number(by) + "}}";
}

QByteArray version(const QByteArray &name, int brighter)
{
    return R"({"name":")" + name + R"(",)" + bright(brighter) + "}";
}

rust::Box<elea::bridge::PhotoStates> states(int brighter, const QByteArrayList &versions)
{
    const QByteArray shown = "{" + bright(brighter) + "}";
    const QByteArray list = "[" + versions.join(",") + "]";
    return elea::bridge::photo_states_of({shown.constData(), size_t(shown.size())}, {list.constData(), size_t(list.size())});
}

} // namespace

// Copies to pass on and the dialogs on them. Nobody is signed in, so no order is ever taken.
class TestCopying : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1000, 900);
        QQmlComponent component(m_engine.get());
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                id: root
                width: 1000
                height: 900
                property bool single: false
                property alias copying: copying
                property alias choices: choices
                property alias progress: progress
                property int retries: 0
                function ask(count, videos, livePhotos) {
                    choices.ask(Array.from({ length: count }, (_, index) => index + 1), videos, livePhotos)
                }
                Copying { id: copying; library: Library }
                CopiesDialog { id: choices; copying: root.copying }
                CopiesProgressDialog { id: progress; copying: root.copying; single: root.single; onRetried: ++root.retries }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_copying = m_root->property("copying").value<Copying *>();
        QVERIFY(m_copying);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void tellsHowFarItIs()
    {
        QCOMPARE(m_copying->arrived(), 0.0);
        m_copying->setProgress({8, 8, 2, 0.5});
        QCOMPARE(m_copying->total(), 8);
        QCOMPARE(m_copying->made(), 8);
        QCOMPARE(m_copying->fetched(), 2);
        QCOMPARE(m_copying->arrived(), 2.5 / 8);
        m_copying->setProgress({1, 1, 1, 0.5});
        QCOMPARE(m_copying->arrived(), 1.0);
    }

    void tellsWhatIsThere()
    {
        m_copying->setSaved(saved(ErrorKind::None, {"/tmp/copies/A-2048.jpg", "/tmp/copies/B (2).jpg"}, 1));
        QCOMPARE(m_copying->status(), Copying::Status::Done);
        QCOMPARE(m_copying->problem(), PhotoLibrary::Problem::None);
        QCOMPARE(m_copying->saved(), 2);
        QCOMPARE(m_copying->missing(), 1);
        QCOMPARE(m_copying->fileName(), u"A-2048.jpg"_s);
        QCOMPARE(m_copying->folder(), QUrl::fromLocalFile(u"/tmp/copies"_s));
    }

    void saysNothingOfCopiesThatWereCancelledBeforeOneWasThere()
    {
        m_copying->setSaved(saved(ErrorKind::Cancelled, {}, 3));
        QCOMPARE(m_copying->status(), Copying::Status::None);
        QCOMPARE(m_copying->problem(), PhotoLibrary::Problem::None);
        m_copying->setSaved(saved(ErrorKind::Cancelled, {"/tmp/copies/A.jpg"}, 2));
        QCOMPARE(m_copying->status(), Copying::Status::Done);
    }

    void anOrderThatIsCancelledIsForgotten()
    {
        QSignalSpy changed(m_copying, &Copying::statusChanged);
        m_copying->order({1}, 2048, false, {});
        QCOMPARE(m_copying->status(), Copying::Status::Ordering);
        m_copying->cancel();
        QCOMPARE(m_copying->status(), Copying::Status::None);
        QCOMPARE(changed.count(), 2);
        // The answer comes all the same.
        QTest::qWait(300);
        QCOMPARE(changed.count(), 2);
        QCOMPARE(m_copying->problem(), PhotoLibrary::Problem::None);
    }

    void savesNothingThatWasNotOrdered()
    {
        m_copying->save(QUrl::fromLocalFile(m_directory.path()));
        QCOMPARE(m_copying->status(), Copying::Status::None);
        m_copying->saveAgain();
        QCOMPARE(m_copying->status(), Copying::Status::None);
    }

    void startsWithTheSmallSizeAndWithoutThePlace()
    {
        ask(3, 0, 0);
        QCOMPARE(named(u"size"_s)->property("current").toInt(), 2048);
        QVERIFY(!named(u"keepPlace"_s)->property("checked").toBool());
        QVERIFY(!named(u"text"_s)->isVisible());
        QVERIFY(shows(u"4096 pixels"_s));
        QVERIFY(shows(u"The names of the files stay, even if they tell a place or a name."_s));
        QVERIFY(!named(u"videoHint"_s)->isVisible());
        QVERIFY(!named(u"livePhotoHint"_s)->isVisible());
        click(named(u"keepPlace"_s));
        QTRY_VERIFY(named(u"keepPlace"_s)->property("checked").toBool());
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!dialog("choices")->property("visible").toBool());

        // Never given away without meaning to.
        ask(1, 0, 0);
        QVERIFY(!named(u"keepPlace"_s)->property("checked").toBool());
        QVERIFY(shows(u"The name of the file stays, even if it tells a place or a name."_s));
    }

    void saysWhatHoldsForVideosAndLivePhotosOnlyWhereThereAreSome()
    {
        ask(5, 2, 1);
        QCOMPARE(named(u"videoHint"_s)->property("text").toString(), u"Videos come in their light version."_s);
        QVERIFY(named(u"livePhotoHint"_s)->isVisible());
        QVERIFY(shows(u"Small in the lower right corner, such as your name. Videos get no text."_s));
        click(button(u"Full size"_s));
        QTRY_VERIFY(!named(u"videoHint"_s)->isVisible());
        QVERIFY(named(u"livePhotoHint"_s)->isVisible());
    }

    void videosAloneHaveTwoSizesAndNoText()
    {
        ask(2, 2, 0);
        QVERIFY(button(u"Light version"_s));
        QVERIFY(!button(u"4096 pixels"_s));
        QVERIFY(!named(u"writes"_s)->isVisible());
        QCOMPARE(named(u"videoHint"_s)->property("text").toString(), u"The light version is smaller and plays everywhere."_s);
    }

    void needsTheTextThatIsAskedFor()
    {
        ask(1, 0, 0);
        QVERIFY(button(u"Make copy"_s)->isEnabled());
        click(named(u"writes"_s));
        QTRY_VERIFY(named(u"text"_s)->hasActiveFocus());
        QVERIFY(!button(u"Make copy"_s)->isEnabled());
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QVERIFY(!button(u"Make copy"_s)->isEnabled());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(m_copying->status(), Copying::Status::None);
        QTest::keyClick(m_window.get(), Qt::Key_A);
        QVERIFY(button(u"Make copy"_s)->isEnabled());
        click(named(u"writes"_s));
        named(u"text"_s)->setProperty("text", QString());
        QTRY_VERIFY(button(u"Make copy"_s)->isEnabled());
    }

    void aPhotoWithVersionsIsCopiedInThoseThatAreTicked()
    {
        QObject *choices = dialog("choices");
        ask(1, 0, 0);
        QVERIFY(!named(u"versionsToCopy"_s)->isVisible());
        close();

        choices->setProperty("versioned", true);
        ask(1, 0, 0);
        auto *versions = choices->property("versions").value<PhotoVersions *>();
        QVERIFY(versions);
        QVERIFY(!named(u"versionsToCopy"_s)->isVisible());
        versions->setStates(states(1, {version("Dark & <b>", -1)}));
        QTRY_VERIFY(named(u"versionsToCopy"_s)->isVisible());
        QVERIFY(shows(u"Dark & <b>"_s) && shows(u"Copy to pass on"_s));
        QVERIFY(isTicked(0) && !isTicked(1) && !isTicked(2));

        click(named(u"copy2"_s));
        QTRY_VERIFY(isTicked(2));
        QVERIFY(shows(u"Copies to pass on"_s) && button(u"Make copies"_s)->isEnabled());
        QCOMPARE(choices->property("copies").toInt(), 2);
        QVERIFY(!named(u"reached"_s)->isVisible());
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QTRY_VERIFY(named(u"copy1"_s)->hasActiveFocus());
        QTRY_VERIFY(named(u"reached"_s)->isVisible());
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QTRY_VERIFY(isTicked(1));
        click(named(u"copy0"_s));
        QTRY_VERIFY(named(u"copy0"_s)->hasActiveFocus() && !named(u"reached"_s)->isVisible());
        click(named(u"copy1"_s));
        QTRY_VERIFY(button(u"Make copy"_s));
        click(named(u"copy2"_s));
        QTRY_VERIFY(!isTicked(2));
        QVERIFY(!button(u"Make copies"_s)->isEnabled());

        // Among many that is brought into sight.
        close();
        QByteArrayList many;
        for (int number = 0; number < 20; ++number)
            many.append(version(QByteArray::number(number), number - 25));
        versions->setStates(states(-6, many));
        ask(1, 0, 0);
        QTRY_VERIFY(named(u"copy19"_s));
        const QQuickItem *strip = named(u"versionsToCopy"_s);
        const QRectF tile = named(u"copy19"_s)->mapRectToItem(strip, named(u"copy19"_s)->boundingRect());
        QVERIFY2(tile.left() >= 0 && tile.right() <= strip->width(), qPrintable(QString::number(tile.left())));
        QVERIFY(isTicked(19));
        versions->setStates(states(1, {version("Dark & <b>", -1)}));

        // The next time it begins with what the photo shows, and of several photos each comes as it shows.
        close();
        ask(1, 0, 0);
        QVERIFY(isTicked(0) && button(u"Make copy"_s)->isEnabled());
        close();
        ask(2, 0, 0);
        QVERIFY(!named(u"versionsToCopy"_s)->isVisible());
        QVERIFY(button(u"Make copies"_s)->isEnabled());
    }

    void anOrderThatIsRefusedKeepsTheChoices()
    {
        ask(2, 0, 0);
        click(button(u"4096 pixels"_s));
        // The refusal may be there before the click returns.
        QObject watching;
        QList<bool> enabledWhileOrdering;
        connect(m_copying, &Copying::statusChanged, &watching, [&] {
            if (m_copying->status() == Copying::Status::Ordering)
                enabledWhileOrdering.append(button(u"Make copies"_s)->isEnabled());
        });
        click(button(u"Make copies"_s));
        QTRY_COMPARE(enabledWhileOrdering, QList<bool>{false});
        QTRY_COMPARE(m_copying->problem(), PhotoLibrary::Problem::Unsupported);
        QTRY_VERIFY(shows(PhotoLibrary::describe(PhotoLibrary::Problem::Unsupported)));
        QVERIFY(dialog("choices")->property("visible").toBool());
        QCOMPARE(named(u"size"_s)->property("current").toInt(), 4096);
        QVERIFY(button(u"Make copies"_s)->isEnabled());

        // It is not told of the next ones.
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!dialog("choices")->property("visible").toBool());
        ask(2, 0, 0);
        QVERIFY(!named(u"problem"_s)->isVisible());
    }

    void saysHowManyAreThereAndHowManyAreNot()
    {
        tell(saved(ErrorKind::None, {"/tmp/copies/A.jpg", "/tmp/copies/B.jpg"}, 0));
        QTRY_VERIFY(shows(u"Copies saved"_s));
        QVERIFY(named(u"saved"_s)->property("text").toString().endsWith(u"in the folder “copies”."_s));
        QVERIFY(!named(u"missing"_s)->isVisible());
        QVERIFY(button(u"Show in Folder"_s));
        QVERIFY(!button(u"Try again"_s));

        tell(saved(ErrorKind::None, {"/tmp/copies/A.jpg"}, 2));
        QTRY_VERIFY(shows(u"Not all copies are there"_s));
        QVERIFY(named(u"missing"_s)->property("text").toString().contains(u"could not be made"_s));
        QVERIFY(!named(u"reason"_s)->isVisible());
        QVERIFY(!button(u"Try again"_s));

        tell(saved(ErrorKind::None, {}, 2));
        QTRY_VERIFY(shows(u"None of the copies could be made."_s));
        QVERIFY(!button(u"Show in Folder"_s));
        click(button(u"Close"_s));
        QTRY_VERIFY(!dialog("progress")->property("visible").toBool());
        QCOMPARE(m_copying->status(), Copying::Status::None);
    }

    void offersToGoOnWhereSomethingKeptItFromBeingDone()
    {
        for (const auto &[error, problem] : {std::pair(ErrorKind::DiskFull, PhotoLibrary::Problem::DiskFull),
                                             std::pair(ErrorKind::FolderForbidden, PhotoLibrary::Problem::FolderForbidden),
                                             std::pair(ErrorKind::FolderGone, PhotoLibrary::Problem::FolderGone),
                                             std::pair(ErrorKind::Offline, PhotoLibrary::Problem::Offline)}) {
            tell(saved(error, {"/tmp/copies/A.jpg"}, 2));
            QTRY_COMPARE(named(u"reason"_s)->property("text").toString(), PhotoLibrary::describeLive(problem));
            QVERIFY(named(u"reason"_s)->isVisible());
            QVERIFY(named(u"missing"_s)->isVisible());
            QVERIFY(button(u"Show in Folder"_s));
            const int before = m_root->property("retries").toInt();
            click(button(u"Try again"_s));
            QTRY_COMPARE(m_root->property("retries").toInt(), before + 1);
        }
    }

    void oneCopyIsCalledByItsName()
    {
        m_root->setProperty("single", true);
        tell(saved(ErrorKind::None, {"/tmp/copies/A&B <b> (2).jpg"}, 0));
        QTRY_VERIFY(shows(u"Copy saved"_s));
        QVERIFY(shows(u"It is called “A&B <b> (2).jpg”."_s));
        tell(saved(ErrorKind::FolderGone, {}, 1));
        QTRY_VERIFY(shows(u"Nothing was saved"_s));
        QVERIFY(!named(u"missing"_s)->isVisible());
        QVERIFY(named(u"reason"_s)->isVisible());
    }

private:
    QObject *dialog(const char *name) const { return m_root->property(name).value<QObject *>(); }

    void ask(int count, int videos, int livePhotos)
    {
        QMetaObject::invokeMethod(m_root.get(), "ask", Q_ARG(QVariant, count), Q_ARG(QVariant, videos),
                                  Q_ARG(QVariant, livePhotos));
        QTRY_VERIFY(dialog("choices")->property("opened").toBool());
    }

    void close()
    {
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!dialog("choices")->property("visible").toBool());
    }

    bool isTicked(int row) const { return named(u"copy%1"_s.arg(row))->property("chosen").toBool(); }

    void tell(const elea::bridge::SavedCopies &result)
    {
        m_copying->setSaved(result);
        QMetaObject::invokeMethod(dialog("progress"), "open");
        QTRY_VERIFY(dialog("progress")->property("opened").toBool());
    }

    static void collect(QQuickItem *item, QList<QQuickItem *> &found)
    {
        found.append(item);
        for (QQuickItem *child : item->childItems())
            collect(child, found);
    }

    QList<QQuickItem *> items() const
    {
        QList<QQuickItem *> found;
        collect(m_window->contentItem(), found);
        return found;
    }

    // The visible one of this name, or any.
    QQuickItem *named(const QString &name) const
    {
        QQuickItem *hidden = nullptr;
        for (QQuickItem *item : items()) {
            if (item->objectName() != name)
                continue;
            if (item->isVisible())
                return item;
            hidden = item;
        }
        return hidden;
    }

    bool shows(const QString &text) const
    {
        return std::ranges::any_of(items(), [&text](const QQuickItem *item) {
            return item->isVisible() && item->property("text").toString() == text;
        });
    }

    // The visible one with this word.
    QQuickItem *button(const QString &text) const
    {
        for (QQuickItem *item : items()) {
            if (item->isVisible() && item->inherits("QQuickAbstractButton") && item->property("text").toString() == text)
                return item;
        }
        return nullptr;
    }

    void click(QQuickItem *item) const
    {
        QVERIFY(item);
        QTRY_VERIFY(item->isVisible() && item->isEnabled());
        // A dialog moves while it appears.
        QTest::qWait(300);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {},
                          item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint());
    }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    Copying *m_copying = nullptr;
};

QTEST_MAIN(TestCopying)
#include "tst_copying.moc"
