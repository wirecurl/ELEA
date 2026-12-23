#include "photolibrary.h"
#include "stackassets.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <functional>
#include <iterator>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

constexpr quint32 kFavorite = 1;
constexpr quint32 kVideo = 1 << 1;

elea::bridge::AssetRow photo(qint64 key, quint32 flags = 0, float ratio = 1.5F)
{
    return {key, 1'797'681'600 - key * 60, ratio, 0x808080, flags, 0, 0, 0};
}

// A view that shows each list of photos as one: a stack, behind its key photo or else its first.
class View : public Assets
{
public:
    struct Pile
    {
        std::vector<elea::bridge::AssetRow> photos;
        qint64 keyPhoto = -1;
    };

    void show(std::vector<Pile> piles)
    {
        m_piles = std::move(piles);
        rust::Vec<elea::bridge::AssetRow> rows;
        for (const Pile &pile : m_piles) {
            const auto key = std::ranges::find(pile.photos, pile.keyPhoto, &elea::bridge::AssetRow::key);
            elea::bridge::AssetRow tile = key == pile.photos.end() ? pile.photos.front() : *key;
            tile.stack = pile.photos.size() > 1 ? quint32(pile.photos.size()) : 0;
            rows.push_back(tile);
        }
        setRows(rows);
    }

    elea::bridge::Stack stackOf(qint64 key) const override
    {
        elea::bridge::Stack stack{{}, -1};
        for (const Pile &pile : m_piles) {
            const auto holds = [&pile](qint64 wanted) {
                return std::ranges::any_of(pile.photos, [wanted](const auto &row) { return row.key == wanted; });
            };
            if (!holds(key) || pile.photos.size() < 2)
                continue;
            std::ranges::copy(pile.photos, std::back_inserter(stack.photos));
            if (holds(pile.keyPhoto))
                stack.key_photo = pile.keyPhoto;
        }
        return stack;
    }

private:
    std::vector<Pile> m_piles;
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

} // namespace

// The viewer over a timeline whose photos the test sets.
class TestViewer : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_engine->addImageProvider(u"asset"_s, new Blank);
        m_view = std::make_unique<View>();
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
                property alias strip: strip
                width: 1000
                height: 700
                Timeline { id: grid; anchors.fill: parent; assets: page.photos }
                Viewer { id: viewer; anchors.fill: parent; timeline: grid }
                StackStrip {
                    id: strip
                    source: grid
                    backdrop: grid
                    stack: viewer.stack
                    current: viewer.member
                    canChange: true
                    onChosen: index => viewer.showMember(index)
                }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.createWithInitialProperties(
            {{u"photos"_s, QVariant::fromValue<Assets *>(m_view.get())}})));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_viewer = m_root->property("viewer").value<QQuickItem *>();
        QVERIFY(m_viewer);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
        m_view.reset();
        m_engine.reset();
        m_library.reset();
    }

    void stepsFromTileToTile()
    {
        m_view->show({burst(), single(20)});
        open(0);
        QCOMPARE(shown(), 11);
        QCOMPARE(member(), 1);
        call("step", 1);
        QCOMPARE(shown(), 20);
        QCOMPARE(member(), -1);
        call("step", -1);
        QCOMPARE(shown(), 11);
    }

    void stepsThroughAStack()
    {
        m_view->show({single(5), burst(), single(20)});
        open(1);
        call("showMember", 2);
        QCOMPARE(shown(), 12);
        call("showMember", 3);
        QCOMPARE(shown(), 12);
        call("showMember", 0);
        QCOMPARE(shown(), 10);
        QCOMPARE(m_viewer->property("index").toInt(), 1);
        call("showMember", -1);
        QCOMPARE(shown(), 10);
        call("step", 1);
        QCOMPARE(shown(), 20);
    }

    void readsThePhotoShownAfreshAtTheSamePlace()
    {
        // The second photo of both stacks is shown, which are of the same size.
        m_view->show({{{photo(10), photo(11, 0, 0.5F)}, 11}, {{photo(20), photo(21, kVideo, 2.0F)}, 21}});
        QSignalSpy playing(m_viewer, SIGNAL(videoChanged()));
        open(0);
        QCOMPARE(m_viewer->property("aspect").toReal(), 0.5);
        QCOMPARE(playing.count(), 0);
        call("step", 1);
        QCOMPARE(shown(), 21);
        QCOMPARE(m_viewer->property("aspect").toReal(), 2.0);
        QVERIFY(m_viewer->property("video").toBool());
    }

    void movesOnWithinTheStackFirst()
    {
        m_view->show({single(5), burst(), single(20)});
        open(1);
        m_view->show({single(5), {{photo(10), photo(12)}, 11}, single(20)});
        QCOMPARE(shown(), 12);
        QCOMPARE(member(), 1);
        // The last of the stack goes back to the one before; alone, that is no stack any more.
        m_view->show({single(5), single(10), single(20)});
        QCOMPARE(shown(), 10);
        QCOMPARE(member(), -1);
        m_view->show({single(5), single(20)});
        QCOMPARE(shown(), 20);
        m_view->show({single(5)});
        QCOMPARE(shown(), 5);
        QVERIFY(m_viewer->isVisible());
        m_view->show({});
        QVERIFY(!m_viewer->isVisible());
    }

    void takesTheShapeOfAPhotoTurnedElsewhere()
    {
        m_view->show({single(5), single(20)});
        open(1);
        QVERIFY(m_viewer->setProperty("zoom", 3));
        m_view->show({single(5), single(20)});
        QCOMPARE(m_viewer->property("zoom").toReal(), 3.0);
        m_view->show({single(5), {{photo(20, 0, 0.5F)}, -1}});
        QCOMPARE(shown(), 20);
        QCOMPARE(m_viewer->property("aspect").toReal(), 0.5);
        QCOMPARE(m_viewer->property("zoom").toReal(), 1.0);
    }

    void keepsThePhotoWhenTheStackShowsAsAnother()
    {
        m_view->show({single(5), burst(), single(20)});
        open(1);
        call("showMember", 2);
        auto changed = burst();
        changed.keyPhoto = 12;
        m_view->show({changed, single(20)});
        QCOMPARE(shown(), 12);
        QCOMPARE(m_viewer->property("index").toInt(), 0);
        changed.keyPhoto = 10;
        m_view->show({single(3), changed});
        QCOMPARE(shown(), 12);
        QCOMPARE(m_viewer->property("index").toInt(), 1);
    }

    void aPhotoTakenOutOfItsStackIsShownOnItsOwn()
    {
        m_view->show({burst(), single(20)});
        open(0);
        m_view->show({{{photo(10), photo(12)}, 12}, single(11), single(20)});
        QCOMPARE(shown(), 11);
        QCOMPARE(member(), -1);
        QCOMPARE(m_viewer->property("index").toInt(), 1);
    }

    void theStripShowsAndPicksThePhotos()
    {
        m_view->show({burst(), single(20)});
        open(0);
        auto *strip = m_root->property("strip").value<QQuickItem *>();
        QVERIFY(strip);
        const auto names = [strip] {
            QStringList found;
            for (QQuickItem *button : buttons(strip))
                found.append(accessibleName(button));
            return found;
        };
        QTRY_COMPARE(names(), (QStringList{u"1 of 3"_s, u"2 of 3, Key Photo"_s, u"3 of 3"_s}));
        auto *pin = strip->findChild<QQuickItem *>(u"makeKeyPhoto"_s);
        QVERIFY(pin);
        QVERIFY(!pin->isEnabled());

        QSignalSpy asked(strip, SIGNAL(keyPhotoChosen()));
        // A press in the timeline beneath would not reach the strip.
        strip->setZ(1);
        click(buttons(strip).at(2));
        QCOMPARE(shown(), 12);
        QVERIFY(pin->isEnabled());
        click(pin);
        QCOMPARE(asked.count(), 1);
        strip->setProperty("canChange", false);
        QVERIFY(!pin->isEnabled());
        strip->setProperty("canChange", true);
        QVERIFY(pin->isEnabled());

        auto changed = burst();
        changed.keyPhoto = 12;
        m_view->show({changed, single(20)});
        QTRY_VERIFY(!pin->isEnabled());
        QCOMPARE(names(), (QStringList{u"1 of 3"_s, u"2 of 3"_s, u"3 of 3, Key Photo"_s}));
    }

    void readsAStackOnlyWhereOneIsShown()
    {
        StackAssets stack;
        QSignalSpy keys(&stack, &StackAssets::keysChanged);
        m_view->show({burst(), {{photo(20, kFavorite), photo(21)}, 99}});
        stack.open(m_view.get(), 12);
        QCOMPARE(stack.keys(), (QList<qint64>{10, 11, 12}));
        QCOMPARE(stack.keyPhoto(), 1);
        QCOMPARE(keys.count(), 1);
        stack.open(m_view.get(), 10);
        QCOMPARE(keys.count(), 1);
        // The key photo is not shown here.
        stack.open(m_view.get(), 21);
        QCOMPARE(stack.keyPhoto(), -1);
        QVERIFY(stack.isFavorite(0));
        QVERIFY(!stack.isFavorite(1));
        stack.open(m_view.get(), 7);
        QCOMPARE(stack.count(), 0);
        stack.open(nullptr, 10);
        QCOMPARE(stack.count(), 0);
        QCOMPARE(keys.count(), 3);
        // Without a library there is nothing to ask what else belongs to them.
        QCOMPARE(m_view->withStacks({11, 20}), (QList<qint64>{11, 20}));
    }

private:
    static View::Pile single(qint64 key)
    {
        return {{photo(key)}, -1};
    }

    static View::Pile burst()
    {
        return {{photo(10), photo(11), photo(12)}, 11};
    }

    void open(int index) const
    {
        call("show", index);
    }

    void call(const char *function, int argument) const
    {
        QVERIFY(QMetaObject::invokeMethod(m_viewer, function, Q_ARG(QVariant, argument)));
    }

    int shown() const
    {
        return m_viewer->property("key").toString().toInt();
    }

    int member() const
    {
        return m_viewer->property("member").toInt();
    }

    static QString accessibleName(QQuickItem *item)
    {
        const QObject *attached = item->findChild<QObject *>(QString(), Qt::FindDirectChildrenOnly);
        for (const QObject *child : item->children()) {
            if (child->inherits("QQuickAccessibleAttached"))
                attached = child;
        }
        return attached ? attached->property("name").toString() : QString();
    }

    // The pictures in the strip, from left to right.
    static QList<QQuickItem *> buttons(QQuickItem *strip)
    {
        QList<QQuickItem *> found;
        const std::function<void(QQuickItem *)> collect = [&](QQuickItem *item) {
            for (QQuickItem *child : item->childItems()) {
                if (child->inherits("QQuickAbstractButton") && child->objectName().isEmpty())
                    found.append(child);
                else
                    collect(child);
            }
        };
        collect(strip);
        std::ranges::sort(found, {}, [](const QQuickItem *item) { return item->x(); });
        return found;
    }

    void click(QQuickItem *item) const
    {
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {},
                          item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint());
    }

    const QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<View> m_view;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QQuickItem *m_viewer = nullptr;
};

QTEST_MAIN(TestViewer)
#include "tst_viewer.moc"
