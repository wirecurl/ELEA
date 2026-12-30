#include "photoversions.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <memory>
#include <utility>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

using Note = PhotoVersions::Note;

// A photo that was only made brighter, or in what only a later version of the app knows.
QByteArray bright(double by, const QByteArray &more = {})
{
    return R"({"mirrored":false,"quarterTurns":0,"straighten":0,"crop":{"left":0,"top":0,"width":1,"height":1},"adjustments":{"exposure":)"
        + QByteArray::number(by) + more + "}}";
}

// A photo with one mask, darker at the top, that has further shapes.
QByteArray masked(const QByteArray &parts)
{
    return R"({"mirrored":false,"quarterTurns":0,"straighten":0,"crop":{"left":0,"top":0,"width":1,"height":1},)"
           R"("masks":[{"gradient":{"from":[0.5,0],"to":[0.5,0.5]},"parts":)"
        + parts + R"(,"adjustments":{"exposure":-1}}]})";
}

QByteArray version(const QByteArray &name, const QByteArray &edit)
{
    return R"({"name":")" + name + R"(","edit":)" + edit + R"(,"style":null})";
}

rust::Box<elea::bridge::PhotoStates> states(const QByteArray &shown, const QByteArrayList &versions)
{
    const QByteArray list = "[" + versions.join(",") + "]";
    const QByteArray state = shown.isEmpty() ? QByteArray() : R"({"edit":)" + shown + "}";
    return elea::bridge::photo_states_of({state.constData(), size_t(state.size())}, {list.constData(), size_t(list.size())});
}

QImage picture(int width, int height)
{
    QImage image(width, height, QImage::Format_RGBX8888);
    image.fill(Qt::gray);
    return image;
}

QStringList titles(const PhotoVersions &versions)
{
    QStringList found;
    for (int row = 0; row < versions.rowCount(); ++row) {
        const QModelIndex index = versions.index(row);
        found.append(versions.data(index, PhotoVersions::NameRole).toString()
                     + (versions.data(index, PhotoVersions::ShownRole).toBool() ? u"*"_s : QString()));
    }
    return found;
}

} // namespace

// What a photo can show, without a library behind it.
class TestPhotoVersions : public QObject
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
        m_strip.reset();
        m_versions.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void listsWhatAPhotoCanShow()
    {
        PhotoVersions versions;
        QVERIFY(!versions.isOffered());
        versions.setStates(states("", {}));
        QCOMPARE(titles(versions), QStringList{u"Original*"_s});
        QVERIFY(!versions.isOffered() && versions.unnamed() == -1);

        versions.setStates(states(bright(1), {}));
        QCOMPARE(titles(versions), (QStringList{u"Shown now*"_s, u"Original"_s}));
        QVERIFY(versions.isOffered() && versions.unnamed() == 0 && versions.shownName().isEmpty());

        versions.setStates(states(bright(1), {version("Dark", bright(-1)), version("Light", bright(1))}));
        QCOMPARE(titles(versions), (QStringList{u"Dark"_s, u"Light*"_s, u"Original"_s}));
        QVERIFY(versions.unnamed() == -1 && versions.shownName() == u"Light"_s && versions.picked() == 1);

        versions.setStates(states("", {version("Dark", bright(-1))}));
        QCOMPARE(titles(versions), (QStringList{u"Dark"_s, u"Original*"_s}));
        QVERIFY(versions.shownName().isEmpty());
    }

    void tellsTheShapesOfMasksApart()
    {
        const QByteArray circle = R"({"circle":{"centre":[0.5,0.2],"radii":[0.1,0.1],"feather":50},"subtracts":true})";
        const QByteArray added = R"({"circle":{"centre":[0.5,0.2],"radii":[0.1,0.1],"feather":50}})";
        // As another app may write the first one.
        const QByteArray spelledOut =
            R"({"subtracts":true,"inverted":false,"strokes":[],"circle":{"feather":50.0,"angle":0,"radii":[0.1,0.1],"centre":[0.5,0.2]}})";
        const QByteArrayList kept{version("Plain", masked("[]")), version("Added", masked("[" + added + "]")),
                                  version("Taken away", masked("[" + circle + "]")),
                                  version("Both", masked("[" + circle + "," + added + "]"))};
        PhotoVersions versions;
        versions.setStates(states(masked("[" + spelledOut + "]"), kept));
        QCOMPARE(titles(versions), (QStringList{u"Plain"_s, u"Added"_s, u"Taken away*"_s, u"Both"_s, u"Original"_s}));
        // What a later shape does counts on what is there by then.
        versions.setStates(states(masked("[" + added + "," + circle + "]"), kept));
        QCOMPARE(titles(versions).constFirst(), u"Shown now*"_s);
        versions.setOpen(true);
        versions.pick(1);
        QVERIFY(versions.isChoosable() && versions.note() != Note::Unknown);
    }

    void copiesWhatIsTickedInTheOrderOfTheRows()
    {
        const auto ticks = [](const PhotoVersions &versions) {
            QString found;
            for (int row = 0; row < versions.rowCount(); ++row)
                found += versions.data(versions.index(row), PhotoVersions::TickedRole).toBool() ? u'x' : u'-';
            return found;
        };
        PhotoVersions versions;
        versions.setKey(1);
        QVERIFY(!versions.isKept() && versions.ticked() == 0 && versions.toCopy().empty());
        versions.setStates(states(bright(1), {}));
        QVERIFY(!versions.isKept());

        const QByteArrayList kept{version("Dark", bright(-1)), version("Light", bright(1))};
        versions.setStates(states(bright(1), kept));
        QVERIFY(versions.isKept() && versions.ticked() == 1);
        QCOMPARE(ticks(versions), u"-x-"_s);
        QVERIFY2(versions.toCopy().empty(), "every server copies what the photo shows");

        versions.tick(2);
        versions.tick(0);
        QCOMPARE(ticks(versions), u"xxx"_s);
        const auto all = versions.toCopy();
        QCOMPARE(all.size(), size_t(3));
        QVERIFY((*all[2])->is_original() && !(*all[0])->is_original() && !(*all[0])->is_same(**all[1]));
        versions.tick(1);
        QCOMPARE(ticks(versions), u"x-x"_s);
        QCOMPARE(versions.toCopy().size(), size_t(2));
        // It is what was looked at that is copied, whatever happens to its name or to the photo.
        versions.setStates(states(bright(2), {version("Night", bright(-1)), version("Dark", bright(1))}));
        QCOMPARE(ticks(versions), u"-x-x"_s);
        versions.tick(1);
        versions.tick(3);
        QVERIFY2(versions.ticked() == 0 && versions.toCopy().empty(), "nor does a tick come back by itself");
        versions.tickShown();
        QCOMPARE(ticks(versions), u"x---"_s);

        versions.tick(3);
        versions.setKey(2);
        versions.setStates(states("", kept));
        QCOMPARE(ticks(versions), u"--x"_s);
        versions.tick(0);
        versions.tick(-1);
        versions.tick(3);
        QCOMPARE(ticks(versions), u"x-x"_s);
        QVERIFY(!(*versions.toCopy().front())->is_original());
    }

    void whatOnlyALaterVersionKnowsIsCopiedOnlyWhereItShows()
    {
        const QByteArray later = bright(1, R"(,"sparkle":1)");
        PhotoVersions versions;
        versions.setStates(states("", {version("Later", later)}));
        versions.tick(0);
        QVERIFY(!versions.data(versions.index(0), PhotoVersions::CopiableRole).toBool());
        QCOMPARE(versions.ticked(), 1);
        versions.setStates(states(later, {version("Later", later)}));
        QVERIFY(versions.data(versions.index(0), PhotoVersions::CopiableRole).toBool());
        versions.tick(1);
        QCOMPARE(versions.toCopy().size(), size_t(2));
    }

    void looksAtWhatIsPickedUntilThePhotoShowsIt()
    {
        PhotoVersions versions;
        versions.setKey(1);
        versions.setStates(states(bright(1), {version("Dark", bright(-1))}));
        versions.setOpen(true);
        QVERIFY(versions.picked() == 0 && !versions.isChoosable() && versions.note() == Note::None);

        versions.pick(1);
        QVERIFY(versions.isChoosable() && !versions.picture());
        QCOMPARE(versions.note(), Note::Loading);
        versions.setPicture(picture(30, 20));
        QCOMPARE(versions.note(), Note::None);
        QCOMPARE(versions.picture()->pixels(), QSize(30, 20));

        // The one before stays until the next is there.
        versions.pick(2);
        QCOMPARE(versions.note(), Note::Loading);
        QCOMPARE(versions.picture()->pixels(), QSize(30, 20));
        versions.setPicture(picture(20, 30));
        QCOMPARE(versions.picture()->pixels(), QSize(20, 30));
        // What nobody waits for any more is not shown.
        versions.setPicture(picture(10, 10));
        QCOMPARE(versions.picture()->pixels(), QSize(20, 30));

        // Not chosen, it stays.
        versions.letGo();
        QVERIFY(versions.picture());
        versions.setStates(states("", {version("Dark", bright(-1))}));
        QVERIFY(versions.picture() && !versions.isChoosable());
        versions.setOpen(false);
        QVERIFY(versions.picture());
        versions.letGo();
        QVERIFY(!versions.picture());
    }

    void backAtWhatThePhotoShowsNothingIsInItsPlace()
    {
        PhotoVersions versions;
        versions.setKey(1);
        versions.setStates(states(bright(1), {version("Dark", bright(-1))}));
        versions.setOpen(true);
        versions.pick(1);
        versions.setPicture(picture(30, 20));
        versions.pick(0);
        QVERIFY(!versions.picture() && versions.note() == Note::None);

        versions.pick(1);
        versions.setPicture(picture(30, 20));
        const QSignalSpy told(&versions, &PhotoVersions::dataChanged);
        versions.setOpen(false);
        QVERIFY(!versions.picture() && versions.picked() == 0);
        // Those who show the rows are told so.
        QCOMPARE(told.count(), 1);
        QVERIFY(versions.data(versions.index(0), PhotoVersions::PickedRole).toBool());

        // Nor is anything of the photo before in the place of another in the same state.
        versions.setOpen(true);
        versions.pick(2);
        versions.setPicture(picture(30, 20));
        versions.setStates(states("", {version("Dark", bright(-1))}));
        QVERIFY(versions.picture());
        versions.setKey(2);
        QVERIFY(!versions.picture() && !versions.isOpen() && versions.rowCount() == 0);
    }

    void saysWhatCannotBeShown()
    {
        PhotoVersions versions;
        versions.setKey(1);
        const QByteArrayList kept{version("Later", bright(-1, R"(,"hologram":3)")), version("Dark", bright(-1))};
        versions.setStates(states(bright(1), kept));
        QCOMPARE(titles(versions), (QStringList{u"Shown now*"_s, u"Later"_s, u"Dark"_s, u"Original"_s}));
        versions.setOpen(true);
        versions.pick(1);
        QVERIFY(versions.note() == Note::Unknown && !versions.isChoosable());

        versions.pick(2);
        versions.setPicture({});
        QVERIFY(versions.note() == Note::Failed && !versions.picture() && versions.isChoosable());
        // What changes elsewhere is no reason to try again.
        versions.setStates(states(bright(1), kept));
        QCOMPARE(versions.note(), Note::Failed);
        versions.pick(3);
        QCOMPARE(versions.note(), Note::Loading);
        versions.pick(2);
        QCOMPARE(versions.note(), Note::Loading);
    }

    void followsWhatIsPicked()
    {
        PhotoVersions versions;
        versions.setStates(states(bright(1), {version("Dark", bright(-1)), version("Darker", bright(-2))}));
        versions.setOpen(true);
        versions.pick(2);
        QCOMPARE(versions.picked(), 2);
        versions.setStates(states(bright(1), {version("Light", bright(1)), version("Darker", bright(-2))}));
        QCOMPARE(titles(versions).at(versions.picked()), u"Darker"_s);
        versions.setStates(states(bright(1), {version("Light", bright(1))}));
        QCOMPARE(titles(versions).at(versions.picked()), u"Light*"_s);
        // Nothing is beside the original any more.
        versions.setStates(states("", {}));
        QVERIFY(!versions.isOpen());
        versions.pick(-1);
        versions.pick(1);
        QCOMPARE(versions.picked(), 0);
    }

    void anEditTakesTheLookBackToThePhoto()
    {
        PhotoVersions versions;
        const QByteArrayList kept{version("Dark", bright(-1))};
        versions.setStates(states(bright(1), kept));
        versions.setOpen(true);
        versions.pick(2);
        versions.setPicture(picture(30, 20));
        QVERIFY(versions.picture());
        // Saved in the editor, turned or taken back.
        versions.setStates(states(bright(2), kept));
        QCOMPARE(titles(versions).at(versions.picked()), u"Shown now*"_s);
        QVERIFY(!versions.isChoosable());

        // The same after one of them was chosen, by its place or by its name.
        versions.pick(2);
        versions.setStates(states("", kept));
        QCOMPARE(titles(versions).at(versions.picked()), u"Original*"_s);
        versions.setStates(states(bright(-1), kept));
        QCOMPARE(titles(versions).at(versions.picked()), u"Dark*"_s);
    }

    void namesAreCheckedAndSuggested()
    {
        PhotoVersions versions;
        versions.setStates(states(bright(1), {version("Dark", bright(-1)), version("Version 1", bright(-2))}));
        QCOMPARE(versions.suggestedName(), u"Version 2"_s);
        QVERIFY(versions.problemOf(u"Light"_s).isEmpty());
        // Counted as people do.
        QVERIFY(versions.problemOf(u" "_s + u"🌅"_s.repeated(80) + u" "_s).isEmpty());
        QCOMPARE(versions.problemOf(u"a"_s.repeated(81)), u"Use at most 80 characters."_s);
        QCOMPARE(versions.problemOf(u"a\tb"_s), u"Use 1 to 80 characters, without tabs and line breaks."_s);
        QVERIFY(versions.problemOf(u"Dark"_s).isEmpty());
        QVERIFY(versions.moved(u" Dark "_s).startsWith(u"“Dark” then stands for this."_s));
        QVERIFY(versions.moved(u"Light"_s).isEmpty());
        QCOMPARE(versions.problemOf(u"Dark"_s, u"Version 1"_s), u"Another version has this name."_s);
        QVERIFY(versions.problemOf(u"Dark"_s, u"Dark"_s).isEmpty());
        QCOMPARE(versions.earlierBeside(u"Version 2"_s), u"Version 3"_s);
        QCOMPARE(versions.earlierBeside(u"Dark"_s), u"Version 2"_s);

        QByteArrayList many;
        for (int number = 1; number <= 20; ++number)
            many.append(version("V" + QByteArray::number(number), bright(-number / 10.0)));
        versions.setStates(states(bright(1), many));
        QCOMPARE(versions.problemOf(u"Light"_s), u"A photo has at most 20 versions. Let go of one first."_s);
        QVERIFY(versions.problemOf(u"V7"_s).isEmpty());
        QVERIFY(versions.earlierBeside(u"V7"_s).isEmpty());
        versions.setStates(states(bright(1), many.mid(1)));
        QVERIFY(versions.earlierBeside(u"Light"_s).isEmpty());
        QCOMPARE(versions.earlierBeside(u"V7"_s), u"Version 1"_s);
    }

    void theStripShowsThemAndWhatCanBeDone()
    {
        show(states(bright(1), {version("Dark & <b>low</b>", bright(-1))}));
        PhotoVersions &versions = *m_versions;
        const auto *tiles = part("versionTiles");
        QTRY_COMPARE(tiles->property("count").toInt(), 3);
        QCOMPARE(nameOf(part("version0")), u"Shown now"_s);
        QCOMPARE(nameOf(part("version1")), u"Dark & <b>low</b>"_s);
        QVERIFY(part("version0")->hasActiveFocus());
        QVERIFY(!part("showVersion")->isVisible() && part("keepVersion")->isVisible() && !part("sharedVersions")->isVisible());

        QSignalSpy chosen(m_strip.get(), SIGNAL(chosen(QString)));
        QSignalSpy closed(m_strip.get(), SIGNAL(closed()));
        step(1);
        QCOMPARE(versions.picked(), 1);
        QVERIFY(part("version1")->hasActiveFocus());
        QTRY_VERIFY(part("showVersion")->isVisible());
        click(part("showVersion"));
        QCOMPARE(chosen.takeFirst().first().toString(), u"Dark & <b>low</b>"_s);
        QVERIFY(part("version1")->hasActiveFocus());
        // There is none beyond the ends.
        step(1);
        step(1);
        QCOMPARE(versions.picked(), 2);
        click(part("version1"));
        QCOMPARE(versions.picked(), 1);
        click(part("closeVersions"));
        QCOMPARE(closed.count(), 1);

        versions.setStates(states(bright(-1), {version("Dark", bright(-1))}));
        QTRY_COMPARE(nameOf(part("version0")), u"Dark, shown everywhere"_s);
        QVERIFY(!part("keepVersion")->isVisible());
        QVERIFY(m_strip->setProperty("shared", true));
        QVERIFY(part("sharedVersions")->isVisible());
    }

    void theMenuFollowsWhatItIsOpenedOn()
    {
        show(states(bright(1), {version("Dark", bright(-1))}));
        PhotoVersions &versions = *m_versions;
        QTRY_VERIFY(find(m_strip.get(), u"version2"_s));
        const auto *menu = m_strip->findChild<QObject *>(u"versionMenu"_s);
        QVERIFY(menu);
        QVERIFY(QMetaObject::invokeMethod(m_strip.get(), "openMenu"));
        QTRY_VERIFY(menu->property("opened").toBool());
        QVERIFY(item("keepItem")->isVisible() && !item("renameItem")->isVisible() && !item("dropItem")->isVisible());
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!menu->property("visible").toBool());

        QTest::mouseClick(m_window.get(), Qt::RightButton, {}, middleOf(part("version1")));
        QTRY_VERIFY(menu->property("opened").toBool());
        QCOMPARE(versions.picked(), 1);
        QVERIFY(!item("keepItem")->isVisible() && item("renameItem")->isVisible() && item("dropItem")->isVisible());
        click(item("renameItem"));
        const auto *dialog = m_strip->findChild<QObject *>(u"renameVersionDialog"_s);
        QTRY_VERIFY(dialog && dialog->property("opened").toBool());
        QCOMPARE(dialog->property("entered").toString(), u"Dark"_s);
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!dialog->property("visible").toBool());
        QTRY_VERIFY(!menu->property("visible").toBool());

        // There is nothing to do about the original.
        QTest::mouseClick(m_window.get(), Qt::RightButton, {}, middleOf(part("version2")));
        QCOMPARE(versions.picked(), 2);
        QTest::qWait(50);
        QVERIFY(!menu->property("visible").toBool());
    }

    void asksForANameThatFits()
    {
        show(states(bright(1), {version("Dark", bright(-1))}));
        PhotoVersions &versions = *m_versions;
        versions.pick(2);
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        QTRY_VERIFY(part("keepVersion")->isVisible());
        click(part("keepVersion"));
        // It is about what the photo shows.
        QCOMPARE(versions.picked(), 0);
        auto *dialog = m_strip->findChild<QObject *>(u"keepVersionDialog"_s);
        QTRY_VERIFY(dialog && dialog->property("opened").toBool());
        QCOMPARE(dialog->property("entered").toString(), u"Version 1"_s);
        QVERIFY(dialog->property("acceptable").toBool());
        auto *field = dialog->findChild<QQuickItem *>(u"name"_s);
        const auto *about = dialog->findChild<QQuickItem *>(u"aboutName"_s);
        QVERIFY(field && about && !about->isVisible());
        field->setProperty("text", u"Dark"_s);
        QVERIFY(about->isVisible() && dialog->property("acceptable").toBool());
        QVERIFY(about->property("text").toString().startsWith(u"“Dark” then stands for this."_s));
        field->setProperty("text", u"a"_s.repeated(81));
        QCOMPARE(about->property("text").toString(), u"Use at most 80 characters."_s);
        QVERIFY(!dialog->property("acceptable").toBool() && field->property("invalid").toBool());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QVERIFY(dialog->property("visible").toBool());
        field->setProperty("text", u"  "_s);
        QVERIFY(!dialog->property("acceptable").toBool());
    }

private:
    void show(rust::Box<elea::bridge::PhotoStates> states)
    {
        m_versions = std::make_unique<PhotoVersions>();
        m_versions->setStates(std::move(states));
        m_versions->setOpen(true);
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(900, 600);
        QQmlComponent component(m_engine.get());
        component.setData("import QtQuick\nimport Elea\nVersionStrip { id: strip; y: 300; source: strip; backdrop: strip }", {});
        m_strip.reset(qobject_cast<QQuickItem *>(
            component.createWithInitialProperties({{u"versions"_s, QVariant::fromValue(m_versions.get())}})));
        QVERIFY2(m_strip, qPrintable(component.errorString()));
        m_strip->setParentItem(m_window->contentItem());
        m_window->show();
        m_window->requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(m_window.get()));
        QVERIFY(QMetaObject::invokeMethod(m_strip.get(), "takeFocus"));
    }

    void step(int by)
    {
        QVERIFY(QMetaObject::invokeMethod(m_strip.get(), "step", Q_ARG(int, by)));
    }

    static QQuickItem *find(QQuickItem *within, const QString &name)
    {
        if (within->objectName() == name)
            return within;
        for (QQuickItem *child : within->childItems()) {
            if (QQuickItem *found = find(child, name))
                return found;
        }
        return nullptr;
    }

    QQuickItem *part(const char *name) const
    {
        QQuickItem *found = find(m_strip.get(), QString::fromLatin1(name));
        if (!found)
            qFatal("no %s", name);
        return found;
    }

    // Of a menu.
    QQuickItem *item(const char *name) const
    {
        auto *found = m_strip->findChild<QQuickItem *>(QString::fromLatin1(name));
        if (!found)
            qFatal("no %s", name);
        return found;
    }

    static QString nameOf(const QQuickItem *item)
    {
        for (const QObject *child : item->children()) {
            if (child->inherits("QQuickAccessibleAttached"))
                return child->property("name").toString();
        }
        return {};
    }

    static QPoint middleOf(const QQuickItem *item)
    {
        return item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint();
    }

    void click(const QQuickItem *item) const
    {
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(item));
    }

    const QTemporaryDir m_directory;
    // Of the strip.
    std::unique_ptr<PhotoVersions> m_versions;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_strip;
};

QTEST_MAIN(TestPhotoVersions)
#include "tst_photoversions.moc"
