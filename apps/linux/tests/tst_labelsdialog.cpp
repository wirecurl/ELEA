#include "assetinfo.h"
#include "keywordoffer.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <initializer_list>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

elea::bridge::PhotoLabels labels(int stars, std::initializer_list<const char *> keywords)
{
    elea::bridge::PhotoLabels labels{true, std::uint8_t(stars), {}};
    for (const char *keyword : keywords)
        labels.keywords.push_back(rust::String(keyword));
    return labels;
}

} // namespace

// What is offered to add, and the dialog on a photo the test sets, as nobody is signed in.
class TestLabelsDialog : public QObject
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
        m_window->resize(1000, 700);
        QQmlComponent component(m_engine.get());
        component.setData("import QtQuick\nimport Elea\nItem {\n width: 1000; height: 700\n"
                          " property alias info: info\n property alias dialog: dialog\n"
                          " AssetInfo { id: info }\n LabelsDialog { id: dialog; info: info }\n}",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_info = m_root->property("info").value<AssetInfo *>();
        m_dialog = m_root->property("dialog").value<QObject *>();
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

    void offersTheUsualKeywordsAndWhatIsTyped()
    {
        KeywordOffer offer;
        offer.setUsed({u"Strand"_s, u"Käse"_s, u"Strandbad"_s, u"a"_s, u"b"_s, u"c"_s, u"d"_s, u"e"_s});
        offer.setTaken({u"käse"_s});
        QCOMPARE(offer.known(), (QStringList{u"Strand"_s, u"Strandbad"_s, u"a"_s, u"b"_s, u"c"_s, u"d"_s}));
        QCOMPARE(offer.fresh(), QString());
        QCOMPARE(offer.whole(), QString());

        offer.setTyped(u" STRANDBAD "_s);
        QCOMPARE(offer.known(), QStringList{u"Strandbad"_s});
        QCOMPARE(offer.whole(), u"Strandbad"_s);
        QCOMPARE(offer.fresh(), QString());

        offer.setTyped(u"strand"_s);
        QCOMPARE(offer.known(), (QStringList{u"Strand"_s, u"Strandbad"_s}));
        QCOMPARE(offer.whole(), u"Strand"_s);

        offer.setTyped(u"  Am   See "_s);
        QCOMPARE(offer.known(), QStringList());
        QCOMPARE(offer.fresh(), u"Am See"_s);
        QCOMPARE(offer.whole(), u"Am See"_s);

        offer.setTyped(u"KÄSE"_s);
        QVERIFY2(offer.known().isEmpty() && offer.fresh().isEmpty() && offer.whole().isEmpty(), "the photo has it");
        offer.setTyped(QString(101, u'x'));
        QVERIFY2(offer.fresh().isEmpty() && offer.whole().isEmpty(), "longer than the server takes");
    }

    void showsWhatThePhotoHasAndFollowsIt()
    {
        open(labels(3, {"Meer", "Strand"}));
        QVERIFY(lit(3) && !lit(4));
        QCOMPARE(texts(u"keyword"_s), (QStringList{u"Meer"_s, u"Strand"_s}));
        QTRY_VERIFY(named(u"keywordField"_s)->hasActiveFocus());
        m_info->setLabels(labels(0, {}));
        QVERIFY(!lit(1));
        QCOMPARE(texts(u"keyword"_s), QStringList());
        QVERIFY(m_dialog->property("visible").toBool());
        m_info->setLabels({});
        QTRY_VERIFY2(!m_dialog->property("visible").toBool(), "the photo is gone");
    }

    void everyChangeIsPassedOnAtOnce()
    {
        open(labels(3, {"Meer"}));
        // Nobody is signed in, so each is refused.
        QSignalSpy refused(m_library.get(), &PhotoLibrary::changeFailed);
        click(named(u"star5"_s));
        QCOMPARE(refused.count(), 1);
        click(named(u"keyword"_s));
        QCOMPARE(refused.count(), 2);

        type(u"Strand"_s);
        QTRY_VERIFY(named(u"newKeyword"_s)->isVisible());
        QCOMPARE(named(u"newKeyword"_s)->property("text").toString(), u"Add “Strand”"_s);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(refused.count(), 3);
        QCOMPARE(named(u"keywordField"_s)->property("text").toString(), QString());

        type(u"meer"_s);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(refused.count(), 3);
        QVERIFY2(m_dialog->property("visible").toBool(), "what the photo has is not added again");
        named(u"keywordField"_s)->setProperty("text", QString());
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_VERIFY(!m_dialog->property("visible").toBool());
    }

private:
    void open(const elea::bridge::PhotoLabels &labels)
    {
        m_info->setLabels(labels);
        QVERIFY(QMetaObject::invokeMethod(m_dialog, "open"));
        QTRY_VERIFY(m_dialog->property("opened").toBool());
    }

    QList<QQuickItem *> all(const QString &name) const
    {
        QList<QQuickItem *> found;
        QList<QQuickItem *> open{m_window->contentItem()};
        while (!open.isEmpty()) {
            QQuickItem *item = open.takeFirst();
            if (item->objectName() == name)
                found.append(item);
            open.append(item->childItems());
        }
        return found;
    }

    QQuickItem *named(const QString &name) const
    {
        const QList<QQuickItem *> found = all(name);
        if (found.isEmpty())
            qFatal("No %s", qPrintable(name));
        return found.first();
    }

    QStringList texts(const QString &name) const
    {
        QStringList texts;
        for (const QQuickItem *item : all(name))
            texts.append(item->property("text").toString());
        return texts;
    }

    bool lit(int star) const { return named(u"star%1"_s.arg(star))->property("lit").toBool(); }

    void click(const QQuickItem *item) const
    {
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, item->mapToScene({item->width() / 2, item->height() / 2}).toPoint());
    }

    void type(const QString &text) const
    {
        named(u"keywordField"_s)->forceActiveFocus();
        for (const QChar character : text)
            QTest::keyClick(m_window.get(), character.toLatin1());
    }

    const QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    AssetInfo *m_info = nullptr;
    QObject *m_dialog = nullptr;
};

QTEST_MAIN(TestLabelsDialog)
#include "tst_labelsdialog.moc"
