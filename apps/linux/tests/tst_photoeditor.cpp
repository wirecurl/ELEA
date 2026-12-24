#include "photoeditor.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickImageProvider>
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

// A grey photo, whose picture is as large.
elea::bridge::OpenedEditor photo(quint32 width, quint32 height)
{
    rust::Vec<std::uint8_t> pixels;
    pixels.reserve(size_t(width) * height * 4);
    for (size_t pixel = 0; pixel < size_t(width) * height * 4; ++pixel)
        pixels.push_back(pixel % 4 == 3 ? 255 : 128);
    return {elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(width, height),
            elea::bridge::new_darkroom(width, height, std::move(pixels))};
}

elea::bridge::OpenedEditor refusal(elea::bridge::ErrorKind error)
{
    return {error, {}, elea::bridge::new_editor(1, 1), elea::bridge::new_darkroom(1, 1, {})};
}

class Blank : public QQuickImageProvider
{
public:
    Blank()
        : QQuickImageProvider(Image)
    {
    }

    QImage requestImage(const QString &, QSize *, const QSize &) override
    {
        QImage image(8, 8, QImage::Format_RGB32);
        image.fill(Qt::gray);
        return image;
    }
};

} // namespace

class TestPhotoEditor : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
    }

    void cleanup()
    {
        m_view = nullptr;
        m_root.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void turnsMirrorsAndGoesBackAndForth()
    {
        PhotoEditor editor;
        editor.setResult(photo(3000, 2000));
        QCOMPARE(editor.status(), PhotoEditor::Status::Ready);
        QVERIFY(editor.isPlain() && !editor.isUnsaved() && !editor.canUndo() && !editor.canRedo());
        QCOMPARE(editor.crop(), QRectF(0, 0, 3000, 2000));

        editor.turn(1);
        QCOMPARE(editor.turned(), 90.0);
        QCOMPARE(editor.frame(), QSizeF(2000, 3000));
        QCOMPARE(editor.photo(), QSizeF(3000, 2000));
        QCOMPARE(editor.pixels(), QSize(2000, 3000));
        QVERIFY(!editor.isPlain() && editor.isUnsaved());
        editor.mirror();
        QVERIFY(editor.isMirrored());
        editor.undo();
        QVERIFY(!editor.isMirrored() && editor.canRedo());
        editor.undo();
        QVERIFY(editor.isPlain() && !editor.isUnsaved() && !editor.canUndo());
        editor.redo();
        QCOMPARE(editor.turned(), 90.0);
        editor.reset();
        QVERIFY(editor.isPlain() && editor.canUndo() && !editor.canRedo());
    }

    void cutsToARatioEitherWay()
    {
        PhotoEditor editor;
        editor.setResult(photo(3000, 2000));
        QVERIFY(!editor.hasOrientation());
        editor.setRatio(PhotoEditor::Ratio::Square);
        QCOMPARE(editor.pixels(), QSize(2000, 2000));
        QVERIFY(!editor.hasOrientation());
        editor.setRatio(PhotoEditor::Ratio::SixteenToNine);
        QCOMPARE(editor.ratio(), PhotoEditor::Ratio::SixteenToNine);
        QVERIFY(editor.hasOrientation() && !editor.isUpright());
        QVERIFY(qAbs(editor.crop().width() / editor.crop().height() - 16.0 / 9) < 0.01);
        editor.setUpright(true);
        QVERIFY(editor.isUpright());
        QVERIFY(qAbs(editor.crop().height() / editor.crop().width() - 16.0 / 9) < 0.01);
    }

    void dragsWithinThePhoto()
    {
        PhotoEditor editor;
        editor.setResult(photo(3000, 2000));
        editor.grab();
        editor.drag(-1, -1, 300, 200);
        editor.drag(-1, -1, 600, 400);
        editor.settle();
        QCOMPARE(editor.crop(), QRectF(600, 400, 2400, 1600));
        editor.grab();
        editor.drag(0, 0, -9000, -100);
        editor.settle();
        QCOMPARE(editor.crop(), QRectF(0, 300, 2400, 1600));
        // They followed each other so soon that they are one step.
        editor.undo();
        QVERIFY(editor.isPlain());
    }

    void aTinyPhotoTakesOnlyWhatItIsLargeEnoughFor()
    {
        PhotoEditor editor;
        editor.setResult(photo(60, 40));
        QVERIFY(editor.takesRatio(PhotoEditor::Ratio::Original));
        QVERIFY(!editor.takesRatio(PhotoEditor::Ratio::SixteenToNine));
        editor.setRatio(PhotoEditor::Ratio::SixteenToNine);
        editor.straighten(45);
        QVERIFY(editor.straightened() < 45);
        QVERIFY(QRectF(QPointF(), editor.frame()).contains(editor.crop()));
        QVERIFY(editor.pixels().width() > 0 && editor.pixels().height() > 0);
    }

    void saysWhyAPhotoCannotBeOpened()
    {
        PhotoEditor editor;
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        editor.setKey(5);
        QCOMPARE(editor.status(), PhotoEditor::Status::Loading);
        // Nobody is signed in.
        QTRY_COMPARE(editor.status(), PhotoEditor::Status::Failed);
        QVERIFY(editor.problem() != PhotoLibrary::Problem::None);
        QVERIFY(editor.original().isEmpty() && !editor.darkroom()->photo());
        QVERIFY(!editor.save().isValid());

        editor.setResult(refusal(elea::bridge::ErrorKind::LaterEdit));
        QCOMPARE(editor.problem(), PhotoLibrary::Problem::LaterEdit);
        editor.setKey(-1);
        QCOMPARE(editor.status(), PhotoEditor::Status::Closed);
        QCOMPARE(editor.problem(), PhotoLibrary::Problem::None);
    }

    void aPhotoLeftBehindDoesNotOpenAnyMore()
    {
        PhotoEditor editor;
        editor.setProperty("library", QVariant::fromValue(m_library.get()));
        editor.setKey(5);
        editor.setKey(-1);
        QSignalSpy opened(&editor, &PhotoEditor::opened);
        QVERIFY(m_library->workers().waitForDone());
        QCoreApplication::processEvents();
        QCOMPARE(opened.count(), 0);
        QCOMPARE(editor.status(), PhotoEditor::Status::Closed);
    }

    void keysEditInTheView()
    {
        show(photo(3000, 2000));
        QTest::keyClick(m_window.get(), Qt::Key_R);
        QCOMPARE(editor()->turned(), 90.0);
        QTest::keyClick(m_window.get(), Qt::Key_R, Qt::ShiftModifier);
        QCOMPARE(editor()->turned(), 0.0);
        QTest::keyClick(m_window.get(), Qt::Key_M);
        QVERIFY(editor()->isMirrored());
        QTest::keyClick(m_window.get(), Qt::Key_Z, Qt::ControlModifier);
        QVERIFY(!editor()->isMirrored());
        QTest::keyClick(m_window.get(), Qt::Key_Y, Qt::ControlModifier);
        QVERIFY(editor()->isMirrored());
        QTest::keyClick(m_window.get(), Qt::Key_Z, Qt::ControlModifier);
        QTest::keyClick(m_window.get(), Qt::Key_Z, Qt::ControlModifier | Qt::ShiftModifier);
        QVERIFY(editor()->isMirrored());
    }

    void theCropIsDraggedAndMovedByKeys()
    {
        show(photo(3000, 2000));
        auto *corner = part("topLeftCorner");
        const QPoint from = middleOf(corner);
        const qreal scaling = part("crop")->width() / 3000;
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, from);
        QTest::mouseMove(m_window.get(), from + QPoint(50, 30));
        QTest::mouseMove(m_window.get(), from + QPoint(100, 60));
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, from + QPoint(100, 60));
        QVERIFY(qAbs(editor()->crop().x() - 100 / scaling) < 2);
        QVERIFY(qAbs(editor()->crop().y() - 60 / scaling) < 2);
        QCOMPARE(editor()->crop().right(), 3000.0);

        part("cropArea")->forceActiveFocus();
        const QRectF before = editor()->crop();
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QVERIFY(qAbs(editor()->crop().x() - (before.x() - 30)) < 0.01);
        QCOMPARE(editor()->crop().width(), before.width());
        part("leftSide")->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Right, Qt::ShiftModifier);
        QVERIFY(qAbs(editor()->crop().width() - (before.width() - 300)) < 0.01);
    }

    void takesDegreesAndGivesTheKeysBack_data()
    {
        QTest::addColumn<QLocale>("locale");
        QTest::addColumn<char>("separator");
        QTest::newRow("English") << QLocale(QLocale::English) << '.';
        QTest::newRow("German") << QLocale(QLocale::German) << ',';
        QTest::newRow("German, typed on a number pad") << QLocale(QLocale::German) << '.';
    }

    void takesDegreesAndGivesTheKeysBack()
    {
        QFETCH(const QLocale, locale);
        QFETCH(const char, separator);
        QLocale::setDefault(locale);
        show(photo(3000, 2000));
        auto *degrees = part("degrees");
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(degrees));
        QTest::keyClick(m_window.get(), Qt::Key_A, Qt::ControlModifier);
        for (const char typed : {'1', '2', separator, '5'})
            QTest::keyClick(m_window.get(), typed);
        QCOMPARE(editor()->straightened(), 0.0);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(editor()->straightened(), 12.5);
        QTest::keyClick(m_window.get(), Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(editor()->straightened(), 0.0);
        QCOMPARE(degrees->property("value").toInt(), 0);
        QCOMPARE(part("straighten")->property("value").toReal(), 0.0);
    }

    void showsTheOriginalForATapOrWhileHeld()
    {
        show(photo(3000, 2000));
        editor()->turn(1);
        const auto shown = [this] { return part("original")->isVisible() && !part("cropFrame")->isVisible(); };
        QTest::keyClick(m_window.get(), Qt::Key_O);
        QVERIFY(shown());
        QCOMPARE(part("originalNote")->property("text").toString(), u"Original"_s);
        QTest::keyClick(m_window.get(), Qt::Key_O);
        QVERIFY(!shown());

        QTest::keyPress(m_window.get(), Qt::Key_O);
        QVERIFY(shown());
        QTest::qWait(400);
        QTest::keyRelease(m_window.get(), Qt::Key_O);
        QVERIFY(!shown());

        // What changes has to be seen.
        QTest::keyClick(m_window.get(), Qt::Key_O);
        QTest::keyClick(m_window.get(), Qt::Key_R);
        QVERIFY(!shown());
        QCOMPARE(editor()->turned(), 180.0);
    }

    void asksBeforeChangesAreLost()
    {
        show(photo(3000, 2000));
        QSignalSpy closed(m_view, SIGNAL(closed()));
        editor()->mirror();
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QCOMPARE(closed.count(), 0);
        auto *dialog = m_view->findChild<QObject *>(u"discardDialog"_s);
        QVERIFY(dialog);
        QTRY_VERIFY(dialog->property("opened").toBool());
        QVERIFY(QMetaObject::invokeMethod(dialog, "reject"));
        QTRY_VERIFY(!dialog->property("visible").toBool());
        QCOMPARE(closed.count(), 0);
        QVERIFY(editor()->isMirrored());

        editor()->undo();
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QCOMPARE(closed.count(), 1);
    }

    void staysOpenWhenAnEditCannotBeSaved()
    {
        show(photo(3000, 2000));
        QSignalSpy closed(m_view, SIGNAL(closed()));
        QSignalSpy saved(m_view, SIGNAL(saved(QString, QString)));
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        editor()->mirror();
        QTest::keyClick(m_window.get(), Qt::Key_S, Qt::ControlModifier);
        QCOMPARE(failed.count(), 1);
        QCOMPARE(closed.count(), 0);
        QVERIFY(editor()->isMirrored() && editor()->canUndo());

        // Without a change there is nothing to save.
        editor()->undo();
        QTest::keyClick(m_window.get(), Qt::Key_S, Qt::ControlModifier);
        QCOMPARE(failed.count(), 1);
        QCOMPARE(closed.count(), 1);
        QCOMPARE(saved.count(), 0);
    }

    void nothingIsEditedBeforeThePhotoIsThere()
    {
        show(refusal(elea::bridge::ErrorKind::LaterEdit));
        QVERIFY(!m_view->property("ready").toBool());
        QVERIFY(!part("save")->isEnabled() && !part("compare")->isEnabled() && !part("mirror")->isEnabled());
        QTest::keyClick(m_window.get(), Qt::Key_R);
        QTest::keyClick(m_window.get(), Qt::Key_O);
        QVERIFY(editor()->isPlain());
        QVERIFY(!part("original")->isVisible());
        QSignalSpy closed(m_view, SIGNAL(closed()));
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QCOMPARE(closed.count(), 1);
    }

private:
    void show(elea::bridge::OpenedEditor opened)
    {
        m_engine = std::make_unique<QQmlEngine>();
        m_engine->addImageProvider(u"asset"_s, new Blank);
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1000, 700);
        QQmlComponent component(m_engine.get());
        component.setData("import QtQuick\nimport Elea\nPhotoEditorView { width: 1000; height: 700 }", {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_view = m_root.get();
        m_view->setParentItem(m_window->contentItem());
        m_window->show();
        m_window->requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(m_window.get()));
        m_view->forceActiveFocus();
        editor()->setKey(1);
        QTRY_COMPARE(editor()->status(), PhotoEditor::Status::Failed);
        const bool opens = opened.error == elea::bridge::ErrorKind::None;
        editor()->setResult(std::move(opened));
        QTRY_COMPARE(m_view->property("ready").toBool(), opens);
    }

    PhotoEditor *editor() const
    {
        return m_view->property("editor").value<PhotoEditor *>();
    }

    QQuickItem *part(const char *name) const
    {
        QQuickItem *item = find(m_view, QString::fromLatin1(name));
        if (!item)
            qFatal("no %s", name);
        return item;
    }

    // Not findChild(), which misses what a Repeater made.
    static QQuickItem *find(QQuickItem *item, const QString &name)
    {
        if (item->objectName() == name)
            return item;
        for (QQuickItem *child : item->childItems()) {
            if (QQuickItem *found = find(child, name))
                return found;
        }
        return nullptr;
    }

    static QPoint middleOf(const QQuickItem *item)
    {
        return item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint();
    }

    const QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QQuickItem *m_view = nullptr;
};

QTEST_MAIN(TestPhotoEditor)
#include "tst_photoeditor.moc"
