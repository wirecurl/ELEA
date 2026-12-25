#include "assets.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <algorithm>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

class TestMonthHeading : public QObject
{
    Q_OBJECT

private slots:
    void countsAgainAfterAReload()
    {
        Assets assets;
        assets.setRows(december(3));
        QQmlEngine engine;
        QQmlComponent component(&engine);
        component.setData("import Elea\nMonthHeading { width: 600; assetIndex: 0 }", {});
        const std::unique_ptr<QObject> heading(
            component.createWithInitialProperties({{u"assets"_s, QVariant::fromValue(&assets)}}));
        QVERIFY2(heading, qPrintable(component.errorString()));
        QVERIFY(shows(*heading, u"3 item(s)"_s));
        assets.setRows(december(2));
        QVERIFY(shows(*heading, u"2 item(s)"_s));
        assets.setRows({});
        QVERIFY(!shows(*heading, u"2 item(s)"_s));
    }

private:
    static rust::Vec<elea::bridge::AssetRow> december(int count)
    {
        rust::Vec<elea::bridge::AssetRow> rows;
        for (int i = 0; i < count; ++i)
            rows.push_back({i + 1, 1'797'681'600 - i, 1'797'681'600 - i, 1.5F, 0x808080, 0, 0, 0, 0});
        return rows;
    }

    static bool shows(const QObject &heading, const QString &text)
    {
        return std::ranges::any_of(heading.findChildren<QQuickItem *>(), [&text](const QQuickItem *item) {
            return item->property("text").toString() == text;
        });
    }
};

QTEST_MAIN(TestMonthHeading)
#include "tst_monthheading.moc"
