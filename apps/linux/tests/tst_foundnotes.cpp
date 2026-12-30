#include "foundnotes.h"

#include <QFontMetricsF>
#include <QGuiApplication>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

QTextCharFormat strong()
{
    QTextCharFormat format;
    format.setFontWeight(QFont::Bold);
    return format;
}

QFont small()
{
    QFont font = QGuiApplication::font();
    font.setPixelSize(13);
    return font;
}

QStringList foundIn(const FoundNotes::Line &line)
{
    QStringList words;
    for (const QTextLayout::FormatRange &range : line.found)
        words.append(line.text.mid(range.start, range.length));
    return words;
}

qreal widthOf(const FoundNotes::Line &line)
{
    QTextLayout layout(line.text, small());
    layout.setFormats(line.found);
    layout.beginLayout();
    const QTextLine row = layout.createLine();
    layout.endLayout();
    return row.naturalTextWidth();
}

const QList<FoundPiece> kNote{{u"Text: "_s, false},
                              {u"we are open from Tuesday to Sunday but never on a "_s, false},
                              {u"Monday"_s, true},
                              {u" unless it is a holiday, then until noon; the next "_s, false},
                              {u"Monday"_s, true},
                              {u" we rest"_s, false}};

} // namespace

class TestFoundNotes : public QObject
{
    Q_OBJECT

private slots:
    void withEnoughRoomAllOfItShows()
    {
        const auto line = FoundNotes::fitted(kNote, 5000, small(), strong());
        QString all;
        for (const FoundPiece &piece : kNote)
            all += piece.text;
        QCOMPARE(line.text, all);
        QCOMPARE(foundIn(line), (QStringList{u"Monday"_s, u"Monday"_s}));
    }

    void whatWasFoundShowsHoweverLittleRoomThereIs_data()
    {
        QTest::addColumn<int>("room");
        for (const int room : {90, 120, 180, 260, 400, 600})
            QTest::addRow("%d", room) << room;
    }

    void whatWasFoundShowsHoweverLittleRoomThereIs()
    {
        QFETCH(int, room);
        const auto line = FoundNotes::fitted(kNote, room, small(), strong());
        QVERIFY2(foundIn(line).contains(u"Monday"_s), qPrintable(line.text));
        QVERIFY2(widthOf(line) <= room + 1, qPrintable(line.text));
        QVERIFY(line.text.contains(u"…"_s));
    }

    void whereItIsFromShowsWithRoomForIt()
    {
        QVERIFY(FoundNotes::fitted(kNote, 130, small(), strong()).text.startsWith("Text: "_L1));
        const QString narrow = FoundNotes::fitted(kNote, 75, small(), strong()).text;
        QVERIFY2(!narrow.contains(u'T'), qPrintable(narrow));
        QVERIFY(narrow.contains("Monday"_L1));
    }

    void aSideThatNeedsLittleLeavesItsRoomToTheOther()
    {
        const QList<FoundPiece> begins{{u"Text: "_s, false}, {u"Monday"_s, true}, kNote[1]};
        const auto line = FoundNotes::fitted(begins, 300, small(), strong());
        QVERIFY(line.text.startsWith("Text: Monday"_L1));
        QVERIFY(widthOf(line) > 260);
        const auto ends = FoundNotes::fitted({kNote[0], kNote[1], kNote[2]}, 300, small(), strong());
        QVERIFY(ends.text.endsWith("Monday"_L1));
        QVERIFY(widthOf(ends) > 260);
    }

    void aWordTooLongForTheTileIsCut()
    {
        const QList<FoundPiece> note{{u"File: "_s, false}, {u"Donaudampfschifffahrtsgesellschaft"_s, true}};
        const auto line = FoundNotes::fitted(note, 90, small(), strong());
        QVERIFY(line.text.endsWith(u"…"_s));
        QVERIFY(!line.found.isEmpty());
        QVERIFY(widthOf(line) <= 91);
    }

    void withoutAnythingFoundTheTextIsCutAtItsEnd()
    {
        const auto line = FoundNotes::fitted({kNote[0], kNote[1]}, 120, small(), strong());
        QVERIFY(line.found.isEmpty());
        QVERIFY(widthOf(line) <= 121);
        QCOMPARE(FoundNotes::fitted({}, 120, small(), strong()).text, QString());
    }

    void aTextByItselfAlwaysShows()
    {
        const QString text = u"You already have this"_s;
        const qreal width = QFontMetricsF(small()).horizontalAdvance(text);
        QCOMPARE(FoundNotes::fitted({{text, false}}, width + 1, small(), strong()).text, text);
        const auto line = FoundNotes::fitted({{text, false}}, width - 20, small(), strong());
        QVERIFY2(line.text.startsWith("You alr"_L1) && line.text.endsWith(u"…"_s), qPrintable(line.text));
        QVERIFY(widthOf(line) <= width - 19);
    }
};

QTEST_MAIN(TestFoundNotes)
#include "tst_foundnotes.moc"
