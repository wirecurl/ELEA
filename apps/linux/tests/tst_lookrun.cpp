#include "assets.h"
#include "lookrun.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

using elea::bridge::ErrorKind;
using elea::bridge::FittingProblem;

elea::bridge::StylablePhotos stylable(int photos, quint32 videos = 0, quint32 later = 0,
                                       quint32 others = 0)
{
    elea::bridge::StylablePhotos found{};
    for (int key = 1; key <= photos; ++key)
        found.photos.push_back(key);
    found.videos = videos;
    found.later = later;
    found.others = others;
    return found;
}

elea::bridge::PhotosStyled styled(quint32 count, std::initializer_list<elea::bridge::MissedPhoto> missed = {})
{
    elea::bridge::PhotosStyled styled{};
    styled.edited.error = ErrorKind::None;
    styled.edited.count = count;
    styled.edited.undo = count > 0 ? "[1]" : "";
    for (const auto &photo : missed)
        styled.missed.push_back(photo);
    return styled;
}

elea::bridge::OpenedEditor photo()
{
    rust::Vec<std::uint8_t> pixels;
    for (int byte = 0; byte < 300 * 200 * 4; ++byte)
        pixels.push_back(byte % 4 == 3 ? 255 : 128);
    return {ErrorKind::None, {}, elea::bridge::new_editor(300, 200), elea::bridge::new_darkroom(300, 200, std::move(pixels), false)};
}

} // namespace

// A look over many photos and the dialog that asks for it. Nobody is signed in, so the test stands in for the library.
class TestLookRun : public QObject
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
                property int finished: 0
                id: root
                property alias actions: actions
                width: 1000
                height: 900
                function ask(keys) { actions.ask(keys, () => ++finished) }
                LookActions {
                    id: actions
                    assets: Assets { objectName: "assets" }
                    finish: () => ++root.finished
                }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_window->show();
        m_window->requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(m_window.get()));
        m_actions = m_root->property("actions").value<QObject *>();
        m_run = m_actions->findChild<LookRun *>();
        QVERIFY(m_run);
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void videosAloneAreRefused()
    {
        QSignalSpy told(m_actions, SIGNAL(told(QString)));
        QVERIFY(QMetaObject::invokeMethod(m_root.get(), "ask", QVariant(QVariantList{4711})));
        QCOMPARE(told.count(), 1);
        m_run->setPhotos(stylable(0, 0, 2));
        QVERIFY(QMetaObject::invokeMethod(m_actions, "choose"));
        QCOMPARE(told[1][0].toString(), PhotoLibrary::describeRefused(PhotoLibrary::Problem::LaterEdit));
        QVERIFY(!dialog());
    }

    void aLookIsChosenOnAPhotoThatStandsForTheOthers()
    {
        open(stylable(12, 2, 1, 3));
        QCOMPARE(dialog()->property("title").toString(), u"Look for 12 photo(s)"_s);
        const QString leftOut = part(u"leftOut"_s)->property("text").toString();
        QVERIFY(leftOut.contains(u"2 video(s)"_s) && leftOut.contains(u"1 photo(s)"_s) && leftOut.contains(u"3 item(s) from others"_s));
        auto *looks = dialog()->findChild<EditLooks *>(u"looks"_s);
        QVERIFY(looks && looks->isForMany());
        QCOMPARE(looks->data(looks->index(0), EditLooks::NameRole).toString(), u"Auto"_s);
        QCOMPARE(looks->row(), -1);
        QVERIFY(!looks->isStyled() && !button(u"Apply to 12 photo(s)"_s)->isEnabled());
        QVERIFY(!part(u"savePreset"_s)->isVisible());

        // No server knows this photo, which says nothing about the others.
        looks->choose(1);
        QTRY_VERIFY(looks->isStyled());
        QCOMPARE(looks->problem(), EditLooks::Problem::Failed);
        QVERIFY(!looks->isExact() && looks->canChangeExact());
        QTRY_VERIFY(button(u"Apply to 12 photo(s)"_s)->isEnabled());
        looks->setExact(true);
        QVERIFY(looks->isExact());
        looks->setExact(false);
        QVERIFY(!looks->isExact());
        QTRY_VERIFY(looks->data(looks->index(0), EditLooks::UsableRole).toBool());
        looks->choose(0);
        QTRY_COMPARE(looks->row(), 0);
        QVERIFY(looks->isCorrection() && !looks->canChangeExact());
        QVERIFY(button(u"Apply to 12 photo(s)"_s)->isEnabled());

        // The next time nothing is chosen.
        QVERIFY(QMetaObject::invokeMethod(dialog(), "close"));
        QTRY_VERIFY(!dialog()->property("visible").toBool());
        open(stylable(1));
        QVERIFY(!looks->isStyled() && !button(u"Apply"_s)->isEnabled());
    }

    void tellsWhatWasDoneAndHowToTakeItBack()
    {
        QSignalSpy edited(m_actions, SIGNAL(edited(QString, QString)));
        open(stylable(3));
        m_run->setResult(styled(3));
        QCOMPARE(edited.count(), 1);
        QCOMPARE(edited[0], QVariantList({u"3 photo(s) changed."_s, u"[1]"_s}));
        QCOMPARE(m_root->property("finished"), 1);
        QTRY_VERIFY(!dialog()->property("visible").toBool());
    }

    void aLookAllOfThemHaveIsNoChange()
    {
        QSignalSpy told(m_actions, SIGNAL(told(QString)));
        open(stylable(3));
        m_run->setResult(styled(0));
        QCOMPARE(told.count(), 1);
        QCOMPARE(m_root->property("finished"), 0);
        QTRY_VERIFY(!dialog()->property("visible").toBool());
    }

    void namesThePhotosItCouldNotBeFittedToAndTriesThemAgain()
    {
        // One of them is in the timeline.
        rust::Vec<elea::bridge::AssetRow> rows;
        rows.push_back({3, 1'797'681'600, 1'797'681'600, 1.5F, 0x808080, 0, 0, 0, 0});
        auto *assets = m_actions->property("assets").value<Assets *>();
        assets->setRows(std::move(rows));
        open(stylable(12));
        dialog()->findChild<EditLooks *>(u"looks"_s)->choose(1);
        QTRY_VERIFY(button(u"Apply to 12 photo(s)"_s)->isEnabled());
        m_run->setResult(styled(5, {{3, FittingProblem::NotReady}, {4, FittingProblem::Offline}, {5, FittingProblem::Failed},
                                    {6, FittingProblem::NotReady}, {7, FittingProblem::NotReady}, {8, FittingProblem::NotReady},
                                    {9, FittingProblem::NotReady}}));
        QCOMPARE(m_run->reason(), EditLooks::Problem::Offline);
        QCOMPARE(m_run->named(), QVariantList({3, 4, 5, 6, 7}));
        QVERIFY(dialog()->property("visible").toBool());
        QCOMPARE(dialog()->property("title").toString(), u"The look could not be fitted to 7 photo(s)"_s);
        QTRY_VERIFY(texts().contains(u"and 2 more"_s));
        QCOMPARE(texts().count(u"Photo of %1, %2"_s.arg(assets->dateText(0, Assets::Span::Day), assets->timeText(0))), 1);
        QCOMPARE(texts().count(u"Photo"_s), 4);
        QVERIFY(part(u"description"_s)->property("text").toString().endsWith(u"Everything else is done."_s));

        // Nobody is signed in.
        QSignalSpy failed(m_run, &LookRun::failed);
        QTRY_VERIFY(m_window->contentItem()->contains(middleOf(button(u"Try again"_s))));
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(button(u"Try again"_s)));
        QTRY_COMPARE(failed.count(), 1);
        QVERIFY(!part(u"failure"_s)->property("text").toString().isEmpty());
        QCOMPARE(m_run->missed(), 7);
        QVERIFY(!m_run->isRunning() && button(u"Try again"_s)->isEnabled());

        m_run->setResult(styled(7));
        QCOMPARE(m_run->missed(), 0);
        QTRY_VERIFY(!dialog()->property("visible").toBool());
    }

    void closingStopsWithoutAWord()
    {
        QSignalSpy edited(m_actions, SIGNAL(edited(QString, QString)));
        QSignalSpy told(m_actions, SIGNAL(told(QString)));
        QSignalSpy failed(m_run, &LookRun::failed);
        open(stylable(3));
        dialog()->findChild<EditLooks *>(u"looks"_s)->choose(1);
        QTRY_VERIFY(button(u"Apply to 3 photo(s)"_s)->isEnabled());
        m_run->start(draft());
        QVERIFY(m_run->isRunning());
        QVERIFY(part(u"progress"_s)->isVisible() && !button(u"Apply to 3 photo(s)"_s)->isEnabled());
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!dialog()->property("visible").toBool());
        QVERIFY(!m_run->isRunning());
        QTest::qWait(100);
        QVERIFY(edited.isEmpty() && told.isEmpty() && failed.isEmpty());
    }

private:
    QObject *dialog() { return m_actions->findChild<QObject *>(u"lookDialog"_s); }
    PhotoEditor *draft() { return dialog()->findChild<PhotoEditor *>(u"draft"_s); }

    // Opens the dialog and hands it a photo as the library would.
    void open(const elea::bridge::StylablePhotos &found)
    {
        m_run->setPhotos(found);
        QVERIFY(QMetaObject::invokeMethod(m_actions, "choose"));
        QTRY_VERIFY(dialog() && dialog()->property("opened").toBool());
        QTRY_COMPARE(draft()->status(), PhotoEditor::Status::Failed);
        draft()->setResult(photo());
    }

    QList<QQuickItem *> shown() const
    {
        QList<QQuickItem *> items{m_window->contentItem()};
        for (qsizetype i = 0; i < items.size(); ++i) {
            for (QQuickItem *child : items[i]->childItems()) {
                if (child->isVisible())
                    items.append(child);
            }
        }
        return items;
    }

    QStringList texts() const
    {
        QStringList texts;
        for (const QQuickItem *item : shown())
            texts.append(item->property("text").toString());
        return texts;
    }

    QQuickItem *button(const QString &text) const
    {
        for (QQuickItem *item : shown()) {
            if (item->inherits("QQuickAbstractButton") && item->property("text") == text)
                return item;
        }
        qFatal("no button %s", qPrintable(text));
    }

    QQuickItem *part(const QString &name)
    {
        auto *item = dialog()->findChild<QQuickItem *>(name);
        if (!item)
            qFatal("no %s", qPrintable(name));
        return item;
    }

    static QPoint middleOf(const QQuickItem *item)
    {
        return item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint();
    }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QObject *m_actions = nullptr;
    LookRun *m_run = nullptr;
};

QTEST_MAIN(TestLookRun)
#include "tst_lookrun.moc"
