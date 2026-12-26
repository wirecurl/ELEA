#include "codetext.h"

#include <QClipboard>
#include <QDesktopServices>
#include <QFile>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSignalSpy>
#include <QTest>
#include <QUrl>

using namespace Qt::StringLiterals;

namespace {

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

    QList<QByteArray> opened;

public slots:
    void take(const QUrl &url)
    {
        opened.append(url.toEncoded());
    }

private:
    static QStringList schemes()
    {
        return {u"http"_s, u"https"_s, u"mailto"_s, u"tel"_s, u"file"_s, u"javascript"_s, u"intent"_s, u"ftp"_s};
    }
};

} // namespace

class TestCodeText : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        QFile file(QStringLiteral(ELEA_CODE_CASES));
        QVERIFY(file.open(QIODevice::ReadOnly));
        m_cases = QJsonDocument::fromJson(file.readAll()).object();
        QVERIFY(!m_cases.isEmpty());
    }

    void opensTheAddressItShowsAndNoOther()
    {
        Opener opener;
        const QJsonArray addresses = m_cases[u"addresses"_s].toArray();
        QVERIFY(!addresses.isEmpty());
        for (const QJsonValue &address : addresses) {
            const QString text = address[u"text"_s].toString();
            CodeText code;
            code.setCode(text);
            QVERIFY2(code.leads(), qPrintable(text));
            QCOMPARE(code.host(), address[u"host"_s].toString());
            QCOMPARE(code.isForeign(), address[u"foreign"_s].toBool());
            QCOMPARE(code.shown(), address[u"before"_s].toString() + address[u"host"_s].toString() + address[u"after"_s].toString());
            code.open();
            QCOMPARE(opener.opened.size(), 1);
            QCOMPARE(QString::fromUtf8(opener.opened.takeFirst()), code.shown());
            code.copy();
            QCOMPARE(QGuiApplication::clipboard()->text(), code.shown());
        }
    }

    void opensNothingElse()
    {
        Opener opener;
        const QJsonArray others = m_cases[u"others"_s].toArray();
        QVERIFY(!others.isEmpty());
        for (const QJsonValue &other : others) {
            CodeText code;
            code.setCode(other.toString());
            QVERIFY2(!code.leads(), qPrintable(other.toString()));
            QCOMPARE(code.host(), QString());
            code.open();
            QVERIFY(opener.opened.isEmpty());
        }
    }

    // Qt escapes some characters that browsers leave as they are.
    void showsAnAddressAsItIsOpened()
    {
        Opener opener;
        CodeText code;
        for (const QString &text : {u"https://example.org/?a=b|c"_s, u"https://example.org/{x}?q=[1]^`#a|b"_s,
                                    u"https://example.org/a//b/../c?x='y'"_s}) {
            code.setCode(text);
            QVERIFY2(code.leads(), qPrintable(text));
            QCOMPARE(code.host(), u"example.org"_s);
            code.open();
            QCOMPARE(QString::fromUtf8(opener.opened.takeLast()), code.shown());
        }
    }

    void whatQtWouldOpenAsAnotherAddressIsText()
    {
        Opener opener;
        CodeText code;
        const QString text = u"https://example.org/%zz?100%"_s;
        code.setCode(text);
        QVERIFY(!code.leads());
        QCOMPARE(code.shown(), text);
        code.open();
        QVERIFY(opener.opened.isEmpty());
    }

    void setsOffWhatWouldNotShow()
    {
        const QJsonArray texts = m_cases[u"texts"_s].toArray();
        QVERIFY(!texts.isEmpty());
        for (const QJsonValue &each : texts) {
            QString shown;
            for (const QJsonValue &piece : each[u"pieces"_s].toArray()) {
                const QString text = piece[u"text"_s].toString();
                shown += piece[u"hidden"_s].toBool() ? u' ' + text + u' ' : text;
            }
            CodeText code;
            code.setCode(each[u"text"_s].toString());
            QCOMPARE(code.shown(), shown);
            code.copy();
            QCOMPARE(QGuiApplication::clipboard()->text(), each[u"text"_s].toString());
        }
    }

    void tellsOnceThatItIsAnother()
    {
        CodeText code;
        QSignalSpy changed(&code, &CodeText::codeChanged);
        code.setCode(u"https://example.org/"_s);
        code.setCode(u"https://example.org/"_s);
        QCOMPARE(changed.count(), 1);
        code.setCode(u"hello"_s);
        QCOMPARE(changed.count(), 2);
        QVERIFY(!code.leads());
        QCOMPARE(code.shown(), u"hello"_s);
    }

private:
    QJsonObject m_cases;
};

QTEST_MAIN(TestCodeText)
#include "tst_codetext.moc"
