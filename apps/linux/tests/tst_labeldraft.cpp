#include "labeldraft.h"

#include <QLocale>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <initializer_list>
#include <memory>
#include <utility>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

using Counted = std::pair<const char *, int>;

elea::bridge::LabelShares shares(int photos, std::initializer_list<std::pair<int, int>> stars,
                                 std::initializer_list<Counted> keywords)
{
    elea::bridge::LabelShares shares{std::uint32_t(photos), {}, {}};
    for (const auto &[many, count] : stars)
        shares.stars.push_back({std::uint8_t(many), std::uint32_t(count)});
    for (const auto &[name, count] : keywords)
        shares.keywords.push_back({rust::String(name), std::uint32_t(count)});
    return shares;
}

QStringList names(const rust::Vec<rust::String> &all)
{
    QStringList names;
    for (const rust::String &name : all)
        names.append(toQString(name));
    return names;
}

// Each keyword as [x], [-] or [ ], with what stands below it.
QStringList rows(const LabelDraft &draft)
{
    QStringList rows;
    for (int row = 0; row < draft.rowCount(); ++row) {
        const QModelIndex at = draft.index(row);
        const auto state = draft.data(at, LabelDraft::MarkRole).value<Qt::CheckState>();
        const QString mark = state == Qt::Checked ? u"[x]"_s : state == Qt::Unchecked ? u"[ ]"_s : u"[-]"_s;
        const QString note = draft.data(at, LabelDraft::NoteRole).toString();
        rows.append(QStringList{mark, draft.data(at, LabelDraft::NameRole).toString(), note}.join(u' ').trimmed());
    }
    return rows;
}

} // namespace

// What several photos are to have, and the dialog that asks it, with what the test says they have, as nobody is signed
// in.
class TestLabelDraft : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase() { QLocale::setDefault(QLocale(QLocale::English, QLocale::UnitedKingdom)); }

    void init()
    {
        QVERIFY(m_directory.isValid());
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(720, 520);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_dialog.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void saysWhatAllHaveAndWhatOnlySome()
    {
        LabelDraft draft;
        draft.setShares(shares(1040, {{5, 12}, {0, 1028}}, {{"Strand", 1040}, {"Zoo", 12}}));
        QCOMPARE(draft.photos(), 1040);
        QCOMPARE(draft.stars(), -1);
        QCOMPARE(draft.starsNote(), u"5 star(s) on 12 of 1,040 and no stars on 1,028 of 1,040"_s);
        QCOMPARE(rows(draft), (QStringList{u"[x] Strand on all 1,040"_s, u"[-] Zoo on 12 of 1,040"_s}));
        QVERIFY(!draft.changes());

        draft.setShares(shares(1, {{3, 1}}, {{"Strand", 1}}));
        QCOMPARE(draft.stars(), 3);
        QCOMPARE(draft.starsNote(), QString());
        QCOMPARE(rows(draft), QStringList{u"[x] Strand"_s});
    }

    void givesAKeywordToAllTakesItAwayAndLeavesIt()
    {
        LabelDraft draft;
        draft.setShares(shares(3, {{0, 3}}, {{"Strand", 3}, {"Zoo", 1}}));
        draft.toggle(1);
        QCOMPARE(rows(draft).last(), u"[x] Zoo all 3 get it"_s);
        QCOMPARE(names(draft.change().add), QStringList{u"Zoo"_s});
        draft.toggle(1);
        QCOMPARE(rows(draft).last(), u"[ ] Zoo taken off everywhere"_s);
        QCOMPARE(names(draft.change().remove), QStringList{u"Zoo"_s});
        QVERIFY(draft.change().add.empty());
        draft.toggle(1);
        QCOMPARE(rows(draft).last(), u"[-] Zoo on 1 of 3"_s);
        QVERIFY(!draft.changes());

        // One that all have can only go.
        draft.toggle(0);
        QCOMPARE(names(draft.change().remove), QStringList{u"Strand"_s});
        draft.toggle(0);
        QVERIFY(!draft.changes());

        draft.add(u"Käse"_s);
        QCOMPARE(rows(draft).last(), u"[x] Käse all 3 get it"_s);
        QCOMPARE(draft.keywords(), (QStringList{u"Strand"_s, u"Zoo"_s, u"Käse"_s}));
        QCOMPARE(names(draft.change().add), QStringList{u"Käse"_s});
        draft.toggle(2);
        QCOMPARE(draft.rowCount(), 2);
        QVERIFY(!draft.changes());
    }

    void leavesTheStarsOfEachUnlessSomeAreChosen()
    {
        LabelDraft draft;
        draft.setShares(shares(3, {{5, 1}, {0, 2}}, {}));
        QVERIFY(!draft.change().rates);
        draft.chooseStars(4, false);
        QCOMPARE(draft.stars(), 4);
        QCOMPARE(draft.starsNote(), u"Then holds for all 3."_s);
        QVERIFY(draft.change().rates);
        QCOMPARE(int(draft.change().stars), 4);
        // The same star again takes them away, and pressing that again leaves them.
        draft.chooseStars(0, false);
        QVERIFY(draft.change().rates && draft.change().stars == 0);
        draft.chooseStars(0, false);
        QCOMPARE(draft.stars(), -1);
        QVERIFY(!draft.changes());
        draft.chooseStars(0, true);
        QVERIFY(draft.change().rates && draft.change().stars == 0);

        draft.setShares(shares(2, {{2, 2}}, {}));
        draft.chooseStars(3, false);
        QVERIFY(draft.changes());
        draft.chooseStars(2, false);
        QVERIFY2(!draft.changes(), "all have them already");
    }

    void theDialogChangesNothingBeforeItIsSaved()
    {
        open(shares(3, {{0, 3}}, {{"Strand", 3}, {"Zoo", 1}}));
        // Nobody is signed in, so saving is refused.
        QSignalSpy refused(m_library.get(), &PhotoLibrary::changeFailed);
        QVERIFY(!button(u"Save"_s)->isEnabled());
        QCOMPARE(texts(u"sharedKeyword"_s), (QStringList{u"Strand"_s, u"Zoo"_s}));
        click(all(u"sharedKeyword"_s).last());
        QCOMPARE(all(u"sharedKeyword"_s).last()->property("checkState").value<Qt::CheckState>(), Qt::Checked);
        click(named(u"star5"_s));
        QVERIFY(button(u"Save"_s)->isEnabled());
        QVERIFY(named(u"star5"_s)->property("lit").toBool());
        named(u"keywordField"_s)->forceActiveFocus();
        for (const char character : {'B', 'o', 'o', 't'})
            QTest::keyClick(m_window.get(), character);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_COMPARE(texts(u"sharedKeyword"_s), (QStringList{u"Strand"_s, u"Zoo"_s, u"Boot"_s}));
        const elea::bridge::LabelChange change = m_dialog->findChild<LabelDraft *>()->change();
        QCOMPARE(names(change.add), (QStringList{u"Zoo"_s, u"Boot"_s}));
        QVERIFY(change.rates && change.stars == 5);
        QCOMPARE(refused.count(), 0);
        click(button(u"Save"_s));
        QCOMPARE(refused.count(), 1);
        QTRY_VERIFY(!m_dialog->property("visible").toBool());
    }

    void theKeysReachEveryKeyword()
    {
        open(shares(3, {{0, 3}}, {{"Strand", 3}, {"Zoo", 1}}));
        QQuickItem *zoo = all(u"sharedKeyword"_s).last();
        zoo->forceActiveFocus();
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(zoo->property("checkState").value<Qt::CheckState>(), Qt::Checked);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(zoo->property("checkState").value<Qt::CheckState>(), Qt::Unchecked);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(zoo->property("checkState").value<Qt::CheckState>(), Qt::PartiallyChecked);
    }

    void theDialogFitsTheSmallestWindow()
    {
        open(shares(3, {{5, 1}, {0, 2}}, {{"a", 1}, {"b", 1}, {"c", 1}, {"d", 1}, {"e", 1}, {"f", 1}, {"g", 1}, {"h", 1}}));
        QTRY_VERIFY(m_dialog->property("opened").toBool());
        QVERIFY2(m_dialog->property("height").toReal() <= m_window->height(), qPrintable(m_dialog->property("height").toString()));
    }

    void whatIsGoneIsNotAskedAbout()
    {
        load();
        QVERIFY(QMetaObject::invokeMethod(m_dialog.get(), "ask", QVariant(QVariantList{7})));
        QVERIFY(!m_dialog->property("visible").toBool());
    }

private:
    void load()
    {
        QQmlComponent component(m_engine.get());
        component.setData("import Elea\nManyLabelsDialog {}", {});
        m_dialog.reset(component.create());
        QVERIFY2(m_dialog, qPrintable(component.errorString()));
        m_dialog->setProperty("parent", QVariant::fromValue(m_window->contentItem()));
    }

    void open(const elea::bridge::LabelShares &shares)
    {
        load();
        m_dialog->findChild<LabelDraft *>()->setShares(shares);
        QVERIFY(QMetaObject::invokeMethod(m_dialog.get(), "open"));
        QTRY_VERIFY(m_dialog->property("opened").toBool());
    }

    template<typename Matches>
    QList<QQuickItem *> find(Matches matches) const
    {
        QList<QQuickItem *> found;
        QList<QQuickItem *> open{m_window->contentItem()};
        while (!open.isEmpty()) {
            QQuickItem *item = open.takeFirst();
            if (item->isVisible() && matches(item))
                found.append(item);
            open.append(item->childItems());
        }
        std::ranges::stable_sort(found, {}, [](const QQuickItem *item) { return item->mapToScene({}).y(); });
        return found;
    }

    QList<QQuickItem *> all(const QString &name) const
    {
        return find([&](const QQuickItem *item) { return item->objectName() == name; });
    }

    QQuickItem *named(const QString &name) const
    {
        const QList<QQuickItem *> found = all(name);
        if (found.isEmpty())
            qFatal("No %s", qPrintable(name));
        return found.first();
    }

    QQuickItem *button(const QString &text) const
    {
        const QList<QQuickItem *> found =
            find([&](const QQuickItem *item) { return item->inherits("QQuickAbstractButton") && item->property("text").toString() == text; });
        if (found.isEmpty())
            qFatal("No %s", qPrintable(text));
        return found.first();
    }

    QStringList texts(const QString &name) const
    {
        QStringList texts;
        for (const QQuickItem *item : all(name))
            texts.append(item->property("text").toString());
        return texts;
    }

    void click(const QQuickItem *item) const
    {
        // Lays out what still waits for the next frame, with which the rows grow and the dialog moves.
        static_cast<void>(m_window->grabWindow());
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, item->mapToScene({item->width() / 2, item->height() / 2}).toPoint());
    }

    const QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QObject> m_dialog;
};

QTEST_MAIN(TestLabelDraft)
#include "tst_labeldraft.moc"
