#include <QDateTime>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

class TestNoticesButton : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(700, 800);
        QQmlComponent component(&m_engine);
        component.setData(R"(
            import QtQuick
            import Elea
            Item {
                property alias button: bell
                width: 700
                height: 800
                Rectangle { id: scene; anchors.fill: parent; color: "black" }
                ShaderEffectSource { id: blurred; sourceItem: scene; visible: false }
                NoticesButton { id: bell; x: 600; y: 10; backdrop: scene; blur: blurred; tint: "#80000000" }
            })",
                          {});
        m_root.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_root->setParentItem(m_window->contentItem());
        m_button = m_root->property("button").value<QQuickItem *>();
        QVERIFY(m_button);
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_root.reset();
        m_window.reset();
    }

    void countsTheUnseenOnTheBell()
    {
        QQuickItem *badge = m_button->findChild<QQuickItem *>(u"badge"_s);
        QVERIFY(badge);
        QVERIFY(!badge->isVisible());
        QCOMPARE(m_button->property("tip").toString(), u"Notifications"_s);

        m_button->setProperty("unseen", 12);
        QVERIFY(badge->isVisible());
        QVERIFY(texts(badge).contains(u"12"_s));
        QCOMPARE(m_button->property("tip").toString(), u"Notifications, 12 new"_s);

        m_button->setProperty("unseen", 0);
        QVERIFY(!badge->isVisible());
    }

    void saysSoWhenThereAreNone()
    {
        open();
        QVERIFY(visibleTexts().contains(u"No notifications"_s));
    }

    void tellsWhoTrashedHowManyAndLetsTheUserAct()
    {
        m_button->setProperty("notices", QVariantList{notice(u"a"_s, false, {1, 2, 3}, 0)});
        open();
        const QStringList shown = visibleTexts();
        QVERIFY2(shown.contains(u"Ben put 3 of your photo(s) in the trash"_s), qPrintable(shown.join(u'|')));
        QVERIFY(!shown.contains(u"No notifications"_s));
        QVERIFY(!shown.contains(u"3 deleted permanently"_s));

        QSignalSpy restored(m_button, SIGNAL(restore(QVariant)));
        click(button(u"Restore"_s));
        QCOMPARE(restored.size(), 1);
        QCOMPARE(restored.first().first().toList(), (QVariantList{1, 2, 3}));

        QSignalSpy marked(m_button, SIGNAL(markSeen(QString)));
        click(button(u"Mark as Seen"_s));
        QCOMPARE(marked.size(), 1);
        QCOMPARE(marked.first().first().toString(), u"a"_s);

        QSignalSpy shownInTrash(m_button, SIGNAL(showInTrash(QString)));
        click(button(u"Show in Trash"_s));
        QCOMPARE(shownInTrash.size(), 1);
        QCOMPARE(shownInTrash.first().first().toString(), u"a"_s);
        QTRY_VERIFY(!popup()->property("visible").toBool());
    }

    void namesSeveralPeopleAndWhatIsLeft()
    {
        QVariantMap several = notice(u"b"_s, true, {7}, 2);
        several[u"names"_s] = u"Ben and Cleo"_s;
        several[u"people"_s] = 2;
        m_button->setProperty("notices", QVariantList{several});
        open();
        const QStringList shown = visibleTexts();
        QVERIFY2(shown.contains(u"Ben and Cleo put 3 of your photo(s) in the trash"_s), qPrintable(shown.join(u'|')));
        QVERIFY(std::ranges::any_of(shown, [](const QString &text) {
            return text.contains(u"1 still in the trash"_s) && text.contains(u"2 deleted permanently"_s);
        }));
        QVERIFY(shown.contains(u"+1"_s));
        QVERIFY(!button(u"Mark as Seen"_s)->isVisible());
    }

    void offersNothingForWhatLeftTheTrash()
    {
        m_button->setProperty("notices", QVariantList{notice(u"c"_s, false, {}, 3)});
        open();
        QVERIFY(!button(u"Restore"_s)->isVisible());
        QVERIFY(!button(u"Show in Trash"_s)->isVisible());
        QVERIFY(button(u"Mark as Seen"_s)->isVisible());
    }

    void tellsWhatNeedsAttention()
    {
        m_button->setProperty("notices", QVariantList{alert(u"d"_s, u"1f"_s), alert(u"e"_s, {}), notice(u"a"_s, true, {}, 3)});
        open();
        const QStringList shown = visibleTexts();
        QCOMPARE(shown.count(u"Something is wrong"_s), 2);
        QCOMPARE(shown.count(u"This is why. Look there."_s), 2);
        QVERIFY2(shown.contains(u"Ben put 3 of your photo(s) in the trash"_s), qPrintable(shown.join(u'|')));
        QCOMPARE(shown.count(u"Restore"_s), 0);
        QVERIFY(!button(u"Show in Trash"_s)->isVisible());
        QCOMPARE(shown.count(u"No Longer Used"_s), 1);
        QCOMPARE(std::ranges::count_if(below(content()), [](const QQuickItem *item) {
            return item->isVisible() && item->property("tip") == u"Mark as Seen"_s;
        }), 2);

        QSignalSpy marked(m_button, SIGNAL(markSeen(QString)));
        click(button(u"Mark as Seen"_s));
        QCOMPARE(marked.size(), 1);
        QCOMPARE(marked.first().first().toString(), u"d"_s);

        m_button->setProperty("saving", true);
        QVERIFY(!button(u"No Longer Used"_s)->isEnabled());
        m_button->setProperty("saving", false);
        QSignalSpy retired(m_button, SIGNAL(retireDevice(QString,QString)));
        click(button(u"No Longer Used"_s));
        QCOMPARE(retired.size(), 1);
        QCOMPARE(retired.first(), (QVariantList{u"1f"_s, u"Pixel"_s}));
        QTRY_VERIFY(!popup()->property("visible").toBool());
    }

    void opensAnAlbumSomebodyShares()
    {
        const QVariantMap shared{{u"id"_s, u"f"_s},
                                 {u"title"_s, u"Ben shared “Lake” with you"_s},
                                 {u"text"_s, u"You can look at it."_s},
                                 {u"album"_s, u"2e"_s},
                                 {u"name"_s, u"Lake"_s},
                                 {u"updatedAt"_s, QDateTime(QDate(2026, 12, 20), QTime(10, 0))},
                                 {u"seen"_s, false}};
        m_button->setProperty("notices", QVariantList{shared, notice(u"a"_s, true, {}, 3)});
        open();
        const QStringList shown = visibleTexts();
        QVERIFY2(shown.contains(u"Ben shared “Lake” with you"_s), qPrintable(shown.join(u'|')));
        QVERIFY(shown.contains(u"You can look at it."_s));
        QCOMPARE(shown.count(u"Open Album"_s), 1);
        QCOMPARE(shown.count(u"Restore"_s) + shown.count(u"No Longer Used"_s), 0);

        QSignalSpy asked(m_button, SIGNAL(showAlbum(QString,QString)));
        click(button(u"Open Album"_s));
        QCOMPARE(asked.size(), 1);
        QCOMPARE(asked.first(), (QVariantList{u"2e"_s, u"Lake"_s}));
        QTRY_VERIFY(!popup()->property("visible").toBool());
    }

    void leadsToWhatGuestsSent()
    {
        m_button->setProperty("notices", QVariantList{QVariantMap{{u"id"_s, u"g"_s},
                                                                  {u"title"_s, u"Mia (guest) sent a photo or video"_s},
                                                                  {u"ofGuests"_s, true},
                                                                  {u"updatedAt"_s, QDateTime(QDate(2026, 12, 20), QTime(10, 0))},
                                                                  {u"seen"_s, false}},
                                                      notice(u"a"_s, true, {}, 3)});
        open();
        const QStringList shown = visibleTexts();
        QVERIFY2(shown.contains(u"Mia (guest) sent a photo or video"_s), qPrintable(shown.join(u'|')));
        QCOMPARE(shown.count(u"Look through"_s), 1);
        QCOMPARE(shown.count(u"Open Album"_s) + shown.count(u"No Longer Used"_s), 0);

        QSignalSpy asked(m_button, SIGNAL(showGuests()));
        click(button(u"Look through"_s));
        QCOMPARE(asked.size(), 1);
        QTRY_VERIFY(!popup()->property("visible").toBool());
    }

    void waitsWhileANoticeIsSavedOrTheLibraryIsReadOnly()
    {
        m_button->setProperty("notices", QVariantList{notice(u"a"_s, false, {1}, 0)});
        m_button->setProperty("saving", true);
        m_button->setProperty("canChange", false);
        open();
        QVERIFY(!button(u"Mark as Seen"_s)->isEnabled());
        QVERIFY(!button(u"Restore"_s)->isEnabled());
        QVERIFY(button(u"Show in Trash"_s)->isEnabled());
        m_button->setProperty("saving", false);
        QVERIFY(button(u"Mark as Seen"_s)->isEnabled());
    }

    void worksFromTheKeyboard()
    {
        m_button->setProperty("notices", QVariantList{notice(u"a"_s, false, {1}, 0)});
        m_button->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QTRY_VERIFY(popup()->property("opened").toBool());

        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QTRY_VERIFY(button(u"Show in Trash"_s)->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QVERIFY(button(u"Restore"_s)->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QVERIFY(button(u"Mark as Seen"_s)->hasActiveFocus());
        QSignalSpy marked(m_button, SIGNAL(markSeen(QString)));
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QCOMPARE(marked.size(), 1);

        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!popup()->property("visible").toBool());
    }

private:
    static QVariantMap alert(const QString &id, const QString &device)
    {
        return {
            {u"id"_s, id},
            {u"title"_s, u"Something is wrong"_s},
            {u"text"_s, u"This is why."_s},
            {u"page"_s, u"Look there."_s},
            {u"updatedAt"_s, QDateTime(QDate(2026, 12, 20), QTime(10, 0))},
            {u"seen"_s, false},
            {u"deviceId"_s, device},
            {u"device"_s, device.isEmpty() ? QString() : u"Pixel"_s},
        };
    }

    static QVariantMap notice(const QString &id, bool seen, const QVariantList &keys, int deleted)
    {
        return {
            {u"id"_s, id},
            {u"names"_s, u"Ben"_s},
            {u"people"_s, 1},
            {u"updatedAt"_s, QDateTime(QDate(2026, 12, 20), QTime(10, 0))},
            {u"seen"_s, seen},
            {u"count"_s, 3},
            {u"deleted"_s, deleted},
            {u"keys"_s, keys},
            // Previews need the asset image provider, which the view's own tests do not run.
            {u"previews"_s, QVariantList{}},
        };
    }

    QObject *popup() const
    {
        auto *found = m_button->findChild<QObject *>(u"noticesPopup"_s);
        if (!found)
            qFatal("No notices popup");
        return found;
    }

    QQuickItem *content() const { return popup()->property("contentItem").value<QQuickItem *>(); }

    void open() const
    {
        click(m_button);
        QTRY_VERIFY(popup()->property("opened").toBool());
    }

    // The items below `root` in the scene; a ListView's delegates are not its QObject children.
    static QList<QQuickItem *> below(QQuickItem *root)
    {
        QList<QQuickItem *> found;
        for (QQuickItem *child : root->childItems())
            found << child << below(child);
        return found;
    }

    static QStringList texts(QQuickItem *root)
    {
        QStringList found;
        for (QQuickItem *item : below(root)) {
            if (item->inherits("QQuickText") && item->isVisible())
                found.append(item->property("text").toString());
        }
        return found;
    }

    QStringList visibleTexts() const { return texts(content()); }

    // The button in the popup that says `text`, or whose tip does, visible or not.
    QQuickItem *button(const QString &text) const
    {
        for (QQuickItem *item : below(content())) {
            if (item->inherits("QQuickAbstractButton")
                && (item->property("text").toString() == text || item->property("tip").toString() == text))
                return item;
        }
        qFatal("No button says %s", qPrintable(text));
    }

    void click(QQuickItem *item) const
    {
        QVERIFY(item->isVisible() && item->isEnabled());
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {},
                          item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint());
    }

    QQmlEngine m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_root;
    QQuickItem *m_button = nullptr;
};

QTEST_MAIN(TestNoticesButton)
#include "tst_noticesbutton.moc"
