#include "assets.h"
#include "photolibrary.h"
#include "phototext.h"

#include <QClipboard>
#include <QDesktopServices>
#include <QGuiApplication>
#include <QLocale>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QStyleHints>
#include <QTemporaryDir>
#include <QTest>
#include <QUrl>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <functional>
#include <memory>
#include <optional>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

constexpr quint32 kVideo = 1 << 1;

class Photos : public Assets
{
public:
    Photos()
    {
        setRows({{1, 1'797'681'600, 1'797'681'600, 2.0F, 0x808080, 0, 0, 0, 0},
                 {2, 1'797'681'000, 1'797'681'000, 2.0F, 0x808080, 0, 0, 0, 0},
                 {3, 1'797'680'000, 1'797'680'000, 2.0F, 0x808080, kVideo, 0, 0, 0}});
    }
};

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

// Stands in for the browser and whatever else the system opens.
class Opener : public QObject
{
    Q_OBJECT

public:
    Opener()
    {
        for (const QString &scheme : schemes())
            QDesktopServices::setUrlHandler(scheme, this, "take");
    }
    ~Opener() override
    {
        for (const QString &scheme : schemes())
            QDesktopServices::unsetUrlHandler(scheme);
    }

    QStringList opened;

public slots:
    void take(const QUrl &url)
    {
        opened.append(url.toString());
    }

private:
    static QStringList schemes()
    {
        return {u"http"_s, u"https"_s, u"mailto"_s, u"tel"_s, u"file"_s, u"javascript"_s};
    }
};

// Words of the same width along a line that lies straight, with a tenth of that behind each.
elea::bridge::TextLine line(const QRectF &place, const QStringList &words, const QString &found = {})
{
    elea::bridge::TextLine line{{}, {}, false};
    for (const QPointF &corner : {place.topLeft(), place.topRight(), place.bottomRight(), place.bottomLeft()})
        line.corners.push_back({corner.x(), corner.y()});
    const double step = 1.0 / double(words.size());
    for (qsizetype i = 0; i < words.size(); ++i) {
        line.words.push_back(
            {rust::String(words[i].toStdString()), double(i) * step, (double(i) + 0.9) * step, words[i] == found});
    }
    return line;
}

elea::bridge::PhotoCode codeAt(const QRectF &place, const QString &text)
{
    elea::bridge::PhotoCode code{{}, rust::String(text.toStdString())};
    for (const QPointF &corner : {place.topLeft(), place.topRight(), place.bottomRight(), place.bottomLeft()})
        code.corners.push_back({corner.x(), corner.y()});
    return code;
}

} // namespace

// The photos are twice as wide as high and fill the width of the window: 1000 by 500, 100 below its top.
class TestTextLayer : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QLocale::setDefault(QLocale(QLocale::English, QLocale::UnitedKingdom));
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_engine->addImageProvider(u"asset"_s, new Blank);
        m_photos = std::make_unique<Photos>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(1000, 700);
        QQmlComponent component(m_engine.get());
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                id: page
                required property Assets photos
                property alias viewer: viewer
                property alias texts: layer
                property string told
                property int moves: 0
                width: 1000
                height: 700
                Timeline { id: grid; anchors.fill: parent; assets: page.photos }
                Viewer { id: viewer; anchors.fill: parent; timeline: grid }
                HoverHandler {
                    id: movement
                    readonly property point spot: movement.point.scenePosition
                    onSpotChanged: ++page.moves
                }
                TextLayer {
                    id: layer
                    anchors.fill: parent
                    photoViewer: viewer
                    onElea: true
                    reducedMotion: true
                    onTold: text => page.told = text
                }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.createWithInitialProperties(
            {{u"photos"_s, QVariant::fromValue<Assets *>(m_photos.get())}})));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_viewer = m_root->property("viewer").value<QQuickItem *>();
        m_layer = m_root->property("texts").value<QQuickItem *>();
        QVERIFY(m_viewer && m_layer);
        m_text = m_layer->findChild<PhotoText *>(u"photoText"_s);
        QVERIFY(m_text);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
        QTest::mouseMove(m_window.get(), QPoint(500, 690));
        QGuiApplication::clipboard()->clear();
        show(0);
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_photos.reset();
        m_engine.reset();
        m_library.reset();
    }

    void aPhotoWithoutTextOffersNone()
    {
        QVERIFY(!offered());
        read({});
        QVERIFY(!offered());
        toggle();
        QVERIFY(!shown());
    }

    void showsTheLinesOnceAskedFor()
    {
        readSign();
        QVERIFY(offered());
        QVERIFY(!shown());
        QVERIFY(items(u"veil"_s).isEmpty());

        toggle();
        QVERIFY(shown());
        QTRY_COMPARE(items(u"veil"_s).size(), 1);
        toggle();
        QTRY_VERIFY(items(u"veil"_s).isEmpty());
    }

    void staysOnUntilTheViewerCloses()
    {
        readSign();
        toggle();
        show(1);
        QVERIFY2(!offered(), "the next photo has not been read yet");
        QVERIFY(items(u"veil"_s).isEmpty());
        readSign();
        QVERIFY(shown());
        show(0);
        QVERIFY2(shown(), "what was read is at hand on the way back");

        QMetaObject::invokeMethod(m_viewer, "close");
        QTRY_VERIFY(!m_viewer->isVisible());
        show(0);
        QVERIFY(offered());
        QVERIFY(!shown());
    }

    void thereIsNoneOnImmichNorInAVideo()
    {
        readSign();
        toggle();
        m_layer->setProperty("onElea", false);
        QVERIFY(!offered());
        QVERIFY(!shown());
        m_layer->setProperty("onElea", true);
        show(2);
        QVERIFY(m_viewer->property("video").toBool());
        QCOMPARE(m_text->key(), -1);
        QVERIFY(!offered());
    }

    void theOriginalHasItsOwnText()
    {
        readSign();
        toggle();
        select({140, 225}, {340, 225});
        QVERIFY(m_text->hasSelection());
        m_text->setOriginal(true);
        QVERIFY(!m_text->hasSelection());
        QVERIFY2(m_text->lines().isEmpty(), "of the original nothing is known yet");
        QVERIFY2(offered(), "the button stays meanwhile");
        read({line({0.6, 0.6, 0.2, 0.1}, {u"before"_s})});
        QCOMPARE(m_text->text(), u"before"_s);
        m_text->setOriginal(false);
        QCOMPARE(m_text->lines().size(), 3);
    }

    void selectsByDragging()
    {
        readSign();
        toggle();
        select({105, 225}, {295, 225});
        QCOMPARE(copied(), u"Open"_s);
        QCOMPARE(items(u"selectedText"_s).size(), 1);
        // Down into the next line, where it goes from one to the other.
        select({305, 225}, {490, 325});
        QCOMPARE(copied(), u"Monday\nwww.example.org"_s);
        // Backwards the same.
        select({475, 225}, {105, 225});
        QCOMPARE(copied(), u"Open Monday"_s);
    }

    void takesNoDragBesideTheLetters()
    {
        readSign();
        toggle();
        select({700, 225}, {300, 225});
        QVERIFY(!m_text->hasSelection());
    }

    void clicksSelectAWordAndALine()
    {
        readSign();
        toggle();
        QStyleHints *hints = QGuiApplication::styleHints();
        const int interval = hints->mouseDoubleClickInterval();
        // QTest leaves half a second between clicks.
        hints->setMouseDoubleClickInterval(2000);
        click({350, 225});
        QVERIFY(!m_text->hasSelection());
        click({350, 225});
        QCOMPARE(copied(), u"Monday"_s);
        click({350, 225});
        QCOMPARE(copied(), u"Open Monday"_s);
        hints->setMouseDoubleClickInterval(interval);
        QCOMPARE(m_viewer->property("zoom").toReal(), 1.0);

        click({700, 225});
        QVERIFY2(!m_text->hasSelection(), "beside the text");
    }

    void shiftExtendsTheSelection()
    {
        readSign();
        toggle();
        click({102, 225});
        QTest::mouseClick(m_window.get(), Qt::LeftButton, Qt::ShiftModifier, QPoint(279, 225));
        QCOMPARE(copied(), u"Open"_s);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, Qt::ShiftModifier, QPoint(479, 225));
        QCOMPARE(copied(), u"Open Monday"_s);
    }

    void selectsAndCopiesAll()
    {
        const QString all = u"Open Monday\nwww.example.org\nCall 030/1234567"_s;
        readSign();
        QVERIFY(QMetaObject::invokeMethod(m_layer, "selectAll"));
        QVERIFY2(!m_text->hasSelection(), "it does not show yet");
        toggle();
        QVERIFY(QMetaObject::invokeMethod(m_layer, "copy"));
        QCOMPARE(QGuiApplication::clipboard()->text(), QString());
        QCOMPARE(m_root->property("told").toString(), QString());

        QVERIFY(QMetaObject::invokeMethod(m_layer, "selectAll"));
        QCOMPARE(copied(), all);
        QCOMPARE(m_root->property("told").toString(), u"Text copied"_s);
        QVERIFY(QMetaObject::invokeMethod(m_layer, "clearSelection"));
        QVERIFY(!m_text->hasSelection());
        QGuiApplication::clipboard()->clear();
        QVERIFY(QMetaObject::invokeMethod(m_layer, "copyAll"));
        QCOMPARE(QGuiApplication::clipboard()->text(), all);
    }

    void puttingTheTextAwayClearsTheSelection()
    {
        readSign();
        toggle();
        select({105, 225}, {295, 225});
        toggle();
        QVERIFY(!m_text->hasSelection());
        select({105, 225}, {295, 225});
        QVERIFY(!m_text->hasSelection());
    }

    void aClickOpensALink()
    {
        const Opener opener;
        readSign();
        toggle();
        click({300, 325});
        QCOMPARE(opener.opened, QStringList{u"https://www.example.org/"_s});
        // What selects does not open.
        select({110, 325}, {400, 325});
        QTest::mouseClick(m_window.get(), Qt::LeftButton, Qt::ShiftModifier, QPoint(450, 325));
        QCOMPARE(opener.opened.size(), 1);
        click({400, 425});
        QCOMPARE(opener.opened.last(), u"tel:0301234567"_s);
    }

    void theKeysReachTheLinks()
    {
        const Opener opener;
        readSign();
        toggle();
        QCOMPARE(items(u"textLink"_s).size(), 2);
        m_layer->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(opener.opened, QStringList{u"https://www.example.org/"_s});
    }

    void opensNothingButPagesMessagesAndCalls()
    {
        const Opener opener;
        for (const QString &address : {u"file:///etc/passwd"_s, u"javascript:alert(1)"_s, u"www.example.org"_s, u""_s})
            PhotoText::open(address);
        QCOMPARE(opener.opened, QStringList());
        PhotoText::open(u"mailto:ada@example.org"_s);
        QCOMPARE(opener.opened, QStringList{u"mailto:ada@example.org"_s});
    }

    void copiesAnAddressTheWayItIsWritten()
    {
        const QClipboard *clipboard = QGuiApplication::clipboard();
        PhotoText::copyAddress(u"https://example.org/a%20b"_s);
        QCOMPARE(clipboard->text(), u"https://example.org/a%20b"_s);
        PhotoText::copyAddress(u"mailto:100%25@example.org"_s);
        QCOMPARE(clipboard->text(), u"100%@example.org"_s);
        PhotoText::copyAddress(u"tel:+49301234567"_s);
        QCOMPARE(clipboard->text(), u"+49301234567"_s);
    }

    void aRightClickTellsWhatCanBeDone()
    {
        const QStringList everywhere{u"Copy"_s, u"Select all"_s, u"Copy all text"_s};
        readSign();
        toggle();
        QTest::mouseClick(m_window.get(), Qt::RightButton, {}, QPoint(350, 225));
        QTRY_COMPARE(menu(), everywhere);
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_COMPARE(menu(), QStringList());
        QTest::mouseClick(m_window.get(), Qt::RightButton, {}, QPoint(300, 325));
        QTRY_COMPARE(menu(), (QStringList{u"Open link"_s, u"Copy link"_s} + everywhere));
    }

    void marksWhatWasLookedForUntilItIsPutAway()
    {
        m_layer->setProperty("find", u"monday"_s);
        QVERIFY(items(u"foundWord"_s).isEmpty());
        read({line({0.1, 0.2, 0.4, 0.1}, {u"Open"_s, u"Monday"_s}, u"Monday"_s)});
        QTRY_COMPARE(items(u"foundWord"_s).size(), 1);
        const QRectF mark = sceneRect(items(u"foundWord"_s).constFirst());
        QVERIFY(mark.contains(QRectF(301, 201, 175, 48)));
        QVERIFY(mark.left() > 290);
        QVERIFY(!shown());
        toggle();
        QCOMPARE(items(u"foundWord"_s).size(), 1);
        toggle();
        QVERIFY(items(u"foundWord"_s).isEmpty());
    }

    void goesWithThePhotoWhenItIsZoomedAndMoved()
    {
        readSign();
        toggle();
        QTest::mouseDClick(m_window.get(), Qt::LeftButton, {}, QPoint(300, 280));
        QTRY_VERIFY(m_viewer->property("zoom").toReal() > 2);
        const auto photo = [this] { return m_viewer->property("photoRect").toRectF(); };
        QRectF before;
        QTRY_VERIFY(std::exchange(before, photo()) == photo());
        const auto at = [&](double x, double y) {
            const QRectF rect = photo();
            return QPointF(rect.x() + x * rect.width(), rect.y() + y * rect.height()).toPoint();
        };
        QTest::mouseDClick(m_window.get(), Qt::LeftButton, {}, at(0.35, 0.25));
        QCOMPARE(copied(), u"Monday"_s);
        const QRectF selected = sceneRect(items(u"selectedText"_s).constFirst());
        QVERIFY(selected.contains(at(0.35, 0.25)));
        QCOMPARE(photo(), before);

        // Between the lines the photo is moved as ever, and the text with it.
        const QPoint from = at(0.3, 0.35);
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, from);
        for (int x = 10; x <= 60; x += 10)
            QTest::mouseMove(m_window.get(), from + QPoint(x, 0), 10);
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, from + QPoint(60, 0));
        QTRY_VERIFY(photo().x() > before.x());
        QTRY_VERIFY(std::exchange(before, photo()) == photo());
        QTest::mouseDClick(m_window.get(), Qt::LeftButton, {}, at(0.35, 0.25));
        QCOMPARE(copied(), u"Monday"_s);
    }

    void thePageSeesThePointerMoveOverText()
    {
        const auto moves = [this] { return m_root->property("moves").toInt(); };
        readSign();
        toggle();
        for (const QPoint &position : {QPoint(700, 400), QPoint(350, 225), QPoint(360, 225), QPoint(300, 325)}) {
            const int before = moves();
            QTest::mouseMove(m_window.get(), position);
            QTRY_VERIFY2(moves() > before, qPrintable(u"at %1, %2"_s.arg(position.x()).arg(position.y())));
        }
        const QList<QQuickItem *> links = items(u"textLink"_s);
        QTRY_VERIFY2(links[0]->property("color") != links[1]->property("color"), "the link pointed at stands out");
        QTest::mouseMove(m_window.get(), QPoint(700, 400));
        QTRY_COMPARE(links[0]->property("color"), links[1]->property("color"));
    }

    void liesAlongATurnedLine()
    {
        elea::bridge::TextLine upwards = line({}, {u"upwards"_s});
        upwards.corners.clear();
        // From the bottom to the top: 50 wide and 200 long on the screen.
        for (const QPointF &corner : {QPointF(0.5, 0.7), QPointF(0.5, 0.3), QPointF(0.55, 0.3), QPointF(0.55, 0.7)})
            upwards.corners.push_back({corner.x(), corner.y()});
        read({upwards});
        toggle();
        QTest::mouseDClick(m_window.get(), Qt::LeftButton, {}, QPoint(525, 350));
        QCOMPARE(copied(), u"upwards"_s);
        const QQuickItem *strip = items(u"selectedText"_s).constFirst();
        QCOMPARE(strip->rotation(), -90.0);
        const QRectF rect = sceneRect(strip);
        QCOMPARE(rect.center(), QPointF(525, 360));
        QVERIFY(rect.height() > rect.width() * 3);
    }

    void lightsTheCodesOnceAskedFor()
    {
        readCode(u"https://example.org/menu"_s);
        QVERIFY(offered());
        QVERIFY(items(u"photoCode"_s).isEmpty());
        toggle();
        QTRY_COMPARE(items(u"veil"_s).size(), 1);
        QCOMPARE(items(u"photoCode"_s).size(), 1);
        const QRectF frame = sceneRect(items(u"photoCode"_s).constFirst());
        QVERIFY(frame.contains(QRectF(601, 201, 198, 198)));
        QVERIFY(frame.width() < 240);
        QVERIFY2(!m_layer->property("selectable").toBool(), "there is no text, so its keys are the page's");
        toggle();
        QTRY_VERIFY(items(u"photoCode"_s).isEmpty());
    }

    void aCodeSaysWhereItLeadsBeforeItOpensAnything()
    {
        const Opener opener;
        const QString address = u"https://user@login.example.org:8443/menu?table=7#top"_s;
        readCode(address);
        toggle();
        click({700, 300});
        QTRY_COMPARE(said(), address);
        QTRY_VERIFY(dialog()->property("opened").toBool());
        QVERIFY(texts().contains(u"Leads to login.example.org:8443"_s));
        QCOMPARE(opener.opened, QStringList());
        QVERIFY2(m_window->activeFocusItem()->objectName() == u"copyCode"_s, "Return opens nothing unread");
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(QGuiApplication::clipboard()->text(), address);
        QCOMPARE(opener.opened, QStringList());

        press(u"Close"_s);
        QTRY_VERIFY(!dialog()->property("visible").toBool());
        QCOMPARE(opener.opened, QStringList());
        click({700, 300});
        QTRY_VERIFY(dialog()->property("opened").toBool());
        press(u"Open page"_s);
        QCOMPARE(opener.opened, QStringList{address});
        QTRY_VERIFY(!dialog()->property("visible").toBool());
    }

    void whatIsNoPageIsOnlyShown()
    {
        const Opener opener;
        const QString network = u"WIFI:T:WPA;S:Guests;P:secret;;"_s;
        readCode(network);
        toggle();
        items(u"photoCode"_s).constFirst()->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_VERIFY(dialog() && dialog()->property("opened").toBool());
        QCOMPARE(said(), network);
        QVERIFY(texts().contains(u"It holds this text:"_s));
        QVERIFY(!texts().contains(u"Open page"_s));
        press(u"Done"_s);
        QTRY_VERIFY(!dialog()->property("visible").toBool());
        QCOMPARE(opener.opened, QStringList());
    }

    void warnsOfLettersThatLookLikeOthers()
    {
        const Opener opener;
        const auto warns = [this] {
            const QStringList all = texts();
            return std::ranges::any_of(all, [](const QString &text) { return text.contains(u"other alphabets"_s); });
        };
        // The first letter is a Cyrillic one.
        readCode(u"https://\u0430pple.example/"_s);
        toggle();
        click({700, 300});
        QTRY_VERIFY(dialog() && dialog()->property("opened").toBool());
        QVERIFY(warns());
        press(u"Close"_s);
        QTRY_VERIFY(!dialog()->property("visible").toBool());
        QCOMPARE(opener.opened, QStringList());
        readCode(u"https://apple.example/"_s);
        click({700, 300});
        QTRY_VERIFY(dialog()->property("opened").toBool());
        QVERIFY(!warns());
    }

    void keepsTheCodesWhenOnlyTheTextIsRead()
    {
        readCode(u"hello"_s);
        toggle();
        PhotoText::Lines lines;
        lines.push_back(line({0.1, 0.2, 0.4, 0.1}, {u"Open"_s}));
        m_text->setLines(lines, std::nullopt);
        QVERIFY(m_text->hasCodes() && m_text->there());
        QCOMPARE(items(u"photoCode"_s).size(), 1);
        QVERIFY(m_layer->property("selectable").toBool());
        read({});
        QVERIFY(!offered());
        QVERIFY(items(u"photoCode"_s).isEmpty());
    }

    void thePageSeesThePointerMoveOverACode()
    {
        readCode(u"hello"_s);
        toggle();
        for (const QPoint &position : {QPoint(650, 250), QPoint(700, 300)}) {
            const int before = m_root->property("moves").toInt();
            QTest::mouseMove(m_window.get(), position);
            QTRY_VERIFY(m_root->property("moves").toInt() > before);
        }
    }

private:
    // A code from 600 to 800 across and from 200 to 400 down.
    void readCode(const QString &text) const
    {
        PhotoText::Codes codes;
        codes.push_back(codeAt({0.6, 0.2, 0.2, 0.4}, text));
        m_text->setLines({}, codes);
    }

    QObject *dialog() const
    {
        return m_layer->findChild<QObject *>(u"codeDialog"_s);
    }

    // What the open dialog shows of the code.
    QString said() const
    {
        const QList<QQuickItem *> shown = items(u"codeText"_s);
        return shown.isEmpty() ? QString() : shown.constFirst()->property("text").toString();
    }

    QStringList texts() const
    {
        QStringList texts;
        for (const QQuickItem *item : visibleItems([](const QQuickItem *) { return true; })) {
            if (const QString text = item->property("text").toString(); !text.isEmpty())
                texts.append(text);
        }
        return texts;
    }

    void press(const QString &name) const
    {
        // The buttons of a dialog lie on each other until its first frame.
        static_cast<void>(m_window->grabWindow());
        for (const QQuickItem *item : visibleItems([](const QQuickItem *) { return true; })) {
            if (item->property("down").isValid() && item->property("text").toString() == name)
                return click(sceneRect(item).center().toPoint());
        }
        QFAIL(qPrintable(u"No button %1"_s.arg(name)));
    }

    void read(std::initializer_list<elea::bridge::TextLine> lines) const
    {
        PhotoText::Lines all;
        for (const elea::bridge::TextLine &each : lines)
            all.push_back(each);
        m_text->setLines(all);
    }

    // Lines from 100 to 500 across, each 50 high: from 200, from 300 and from 400.
    void readSign() const
    {
        read({line({0.1, 0.2, 0.4, 0.1}, {u"Open"_s, u"Monday"_s}), line({0.1, 0.4, 0.4, 0.1}, {u"www.example.org"_s}),
              line({0.1, 0.6, 0.4, 0.1}, {u"Call"_s, u"030/1234567"_s})});
    }

    void show(int index) const
    {
        QMetaObject::invokeMethod(m_viewer, "show", Q_ARG(QVariant, index));
        QTRY_VERIFY(m_viewer->property("settled").toBool());
    }

    void toggle() const
    {
        QVERIFY(QMetaObject::invokeMethod(m_layer, "toggle"));
    }

    bool offered() const
    {
        return m_layer->property("offered").toBool();
    }

    bool shown() const
    {
        return m_layer->property("shown").toBool();
    }

    QString copied() const
    {
        QGuiApplication::clipboard()->clear();
        QMetaObject::invokeMethod(m_layer, "copy");
        return QGuiApplication::clipboard()->text();
    }

    void click(QPoint position) const
    {
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, position);
    }

    void select(QPoint from, QPoint to) const
    {
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, from);
        QTest::mouseMove(m_window.get(), (from + to) / 2);
        QTest::mouseMove(m_window.get(), to);
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, to);
    }

    QList<QQuickItem *> visibleItems(const std::function<bool(const QQuickItem *)> &wanted) const
    {
        QList<QQuickItem *> found;
        QList<QQuickItem *> open{m_window->contentItem()};
        while (!open.isEmpty()) {
            QQuickItem *item = open.takeFirst();
            if (!item->isVisible() || item->opacity() == 0)
                continue;
            if (wanted(item))
                found.append(item);
            open.append(item->childItems());
        }
        return found;
    }

    QList<QQuickItem *> items(const QString &name) const
    {
        return visibleItems([&](const QQuickItem *item) { return item->objectName() == name; });
    }

    QStringList menu() const
    {
        QStringList rows;
        const auto isRow = [](const QQuickItem *item) { return item->inherits("QQuickMenuItem"); };
        for (const QQuickItem *item : visibleItems(isRow))
            rows.append(item->property("text").toString());
        return rows;
    }

    static QRectF sceneRect(const QQuickItem *item)
    {
        return item->mapRectToScene(QRectF(QPointF(), item->size()));
    }

    const QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<Photos> m_photos;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QQuickItem *m_viewer = nullptr;
    QQuickItem *m_layer = nullptr;
    PhotoText *m_text = nullptr;
};

QTEST_MAIN(TestTextLayer)
#include "tst_textlayer.moc"
