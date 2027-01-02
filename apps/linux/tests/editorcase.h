#pragma once

#include "editcontrols.h"
#include "edithistory.h"
#include "foundsubject.h"
#include "fullpicture.h"
#include "masktool.h"
#include "photoeditor.h"
#include "spottool.h"

#include <QAccessible>
#include <QElapsedTimer>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTemporaryDir>
#include <QTest>
#include <QtMath>

#include <memory>

using namespace Qt::StringLiterals;

// A grey photo, whose picture is as large.
inline elea::bridge::OpenedEditor photo(quint32 width, quint32 height)
{
    rust::Vec<std::uint8_t> pixels;
    pixels.reserve(size_t(width) * height * 4);
    for (size_t pixel = 0; pixel < size_t(width) * height * 4; ++pixel)
        pixels.push_back(pixel % 4 == 3 ? 255 : 128);
    return {elea::bridge::ErrorKind::None, {}, elea::bridge::new_editor(width, height),
            elea::bridge::new_darkroom(width, height, std::move(pixels), false)};
}

// Something else in the place of the photo, in Display P3.
inline elea::bridge::WideRoom wide(quint32 width, quint32 height)
{
    rust::Vec<std::uint8_t> pixels;
    pixels.reserve(size_t(width) * height * 4);
    for (quint32 pixel = 0; pixel < width * height; ++pixel) {
        for (const int channel : {250, 90, 20, 255})
            pixels.push_back(std::uint8_t(channel));
    }
    return {elea::bridge::WideState::Ready, elea::bridge::new_darkroom(width, height, std::move(pixels), true)};
}

// By how many degrees the photo is turned clockwise, 0 to 360.
inline qreal turned(const PhotoEditor &editor)
{
    const QMatrix4x4 placing = editor.placing();
    const qreal degrees = qRadiansToDegrees(std::atan2(-placing(0, 1), placing(1, 1)));
    return qRound(degrees < 0 ? degrees + 360 : degrees);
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

// Shows the editor as the app does, with a library that answers only what a test has it answer.
class EditorCase : public QObject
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

protected:
    using Setting = EditAmount::Setting;
    using LightSetting = elea::bridge::LightSetting;
    enum class Part { Looks, Crop, Light, Colour, Detail, Masks, Retouch };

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

    void open(Part part)
    {
        QVERIFY(m_view->setProperty("part", int(part)));
        settleLayout();
    }

    FullPicture *picture() const
    {
        return m_view->findChild<FullPicture *>(u"magnifiedPicture"_s);
    }

    static QImage grey(int width, int height)
    {
        QImage image(width, height, QImage::Format_RGBX8888);
        image.fill(QColor(128, 128, 128));
        return image;
    }

    static PhotoLibrary::SubjectAnswer answered(elea::bridge::SubjectState state, elea::bridge::ErrorKind error)
    {
        return std::make_shared<const elea::bridge::SubjectAnswer>(
            elea::bridge::SubjectAnswer{state, error, foundSubject()});
    }

    static PhotoLibrary::SubjectAnswer found()
    {
        return answered(elea::bridge::SubjectState::Found, elea::bridge::ErrorKind::None);
    }

    static PhotoLibrary::SubjectAnswer foundTheSky()
    {
        return std::make_shared<const elea::bridge::SubjectAnswer>(
            elea::bridge::SubjectAnswer{elea::bridge::SubjectState::Found, elea::bridge::ErrorKind::None, foundSky()});
    }

    static PhotoLibrary::PersonsAnswer personsFound(std::initializer_list<Somebody> all)
    {
        return std::make_shared<const elea::bridge::PersonsAnswer>(elea::bridge::PersonsAnswer{
            elea::bridge::SubjectState::Found, elea::bridge::ErrorKind::None, foundPersons(all)});
    }

    // What a screen reader calls it.
    QString readOut(const char *name) const
    {
        const QAccessibleInterface *read = QAccessible::queryAccessibleInterface(part(name));
        return read ? read->text(QAccessible::Name) : QString();
    }

    // Which only a server that draws them lets one change.
    void openMasks()
    {
        QVERIFY(m_view->setProperty("detailed", true) && m_view->setProperty("masking", true));
        open(Part::Masks);
    }

    // With what the photo was opened with, which the history leaves out until it knows what was saved.
    void openHistory()
    {
        choose("showHistory");
        QTRY_VERIFY(!m_view->findChild<EditHistory *>(u"history"_s)->isLoading());
    }

    SpotTool *spots() const
    {
        return m_view->findChild<SpotTool *>(u"spotTool"_s);
    }

    // On the screen, of a place in the photo.
    QPoint at(qreal x, qreal y) const
    {
        const QQuickItem *layer = part("spotLayer");
        return layer->mapToScene(layer->property("corner").toPointF() + QPointF(x, y) * spots()->scaling()).toPoint();
    }

    MaskTool *tool() const
    {
        return m_view->findChild<MaskTool *>(u"maskTool"_s);
    }

    QStringList chips() const
    {
        QStringList names;
        for (int index = 0; QQuickItem *chip = find(m_view, u"mask%1"_s.arg(index)); ++index)
            names.append(chip->property("text").toString());
        return names;
    }

    // Those of the chosen mask in its list.
    QStringList shapes() const
    {
        QStringList names;
        for (int index = 0; QQuickItem *row = find(m_view, u"shape%1"_s.arg(index)); ++index)
            names.append(row->property("text").toString());
        return names;
    }

    // Something in a menu, seen or not.
    QQuickItem *item(const char *name) const
    {
        auto *found = m_view->findChild<QQuickItem *>(QString::fromLatin1(name));
        if (!found)
            qFatal("no %s", name);
        return found;
    }

    // From a menu within that of the plus.
    void pickShape(const char *menuName, const char *name)
    {
        settleLayout();
        click("addMask");
        auto *all = m_view->findChild<QObject *>(u"addMaskMenu"_s);
        auto *menu = m_view->findChild<QObject *>(QString::fromLatin1(menuName));
        QVERIFY(all && menu);
        QTRY_VERIFY(all->property("opened").toBool());
        QVERIFY(QMetaObject::invokeMethod(menu, "open"));
        QTRY_VERIFY(menu->property("opened").toBool());
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(item(name)));
        QTRY_VERIFY(!all->property("visible").toBool());
        settleLayout();
    }

    void drag(QPoint from, QPoint to)
    {
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, from);
        QTest::mouseMove(m_window.get(), (from + to) / 2);
        QTest::mouseMove(m_window.get(), to);
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, to);
    }

    // The section of that name.
    void open(const char *name)
    {
        click("opener", part(name));
        settleLayout();
    }

    void click(const char *name, QQuickItem *within = nullptr)
    {
        QQuickItem *item = within ? find(within, QString::fromLatin1(name)) : part(name);
        QVERIFY(item && item->isVisible());
        bringIntoView(item);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(item));
    }

    // Switches the comparison by a tap of its key. Under load the tap may last as long as holding the key, which leaves
    // the comparison off; then it takes another one.
    void compare()
    {
        const auto *peek = part("compare")->property("peek").value<QObject *>();
        const auto on = [peek] { return peek->property("on").toBool(); };
        const bool wasOn = on();
        QElapsedTimer tap;
        do {
            tap.start();
            QTest::keyClick(m_window.get(), Qt::Key_O);
        } while (!wasOn && !on() && tap.elapsed() >= peek->property("holdTime").toInt());
    }

    // From the menu of the header.
    void choose(const char *name)
    {
        pick("more", "moreMenu", name);
    }

    // From the menu a button opens.
    void pick(const char *button, const char *menuName, const char *name)
    {
        settleLayout();
        click(button);
        const auto *menu = m_view->findChild<QObject *>(QString::fromLatin1(menuName));
        QVERIFY(menu);
        QTRY_VERIFY(menu->property("opened").toBool());
        auto *item = m_view->findChild<QQuickItem *>(QString::fromLatin1(name));
        QVERIFY(item && item->isVisible() && item->isEnabled());
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(item));
        QTRY_VERIFY(!menu->property("visible").toBool());
    }

    void settleLayout()
    {
        // Lays the items out on the way.
        QVERIFY(!m_window->grabWindow().isNull());
    }

    // Scrolls the panel to it.
    static void bringIntoView(QQuickItem *item)
    {
        for (QQuickItem *flickable = item->parentItem(); flickable; flickable = flickable->parentItem()) {
            if (!flickable->inherits("QQuickFlickable"))
                continue;
            const qreal top = item->mapToItem(flickable, QPointF()).y();
            const qreal below = top + item->height() - flickable->height();
            const qreal by = top < 0 ? top : qMax(0.0, below);
            flickable->setProperty("contentY", flickable->property("contentY").toReal() + by);
            return;
        }
    }

    QQuickItem *amount(Setting setting) const
    {
        return part(qPrintable(u"amount%1"_s.arg(int(setting))));
    }

    double value(LightSetting setting, std::uint8_t index = 0) const
    {
        return editor()->settings().amount(setting, index);
    }

    // Whether the panel shows all of it.
    QStringList titles() const
    {
        const auto *history = m_view->findChild<EditHistory *>(u"history"_s);
        QStringList titles;
        for (int row = 0; row < history->rowCount(); ++row)
            titles.append(history->data(history->index(row), EditHistory::TitleRole).toString());
        return titles;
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
