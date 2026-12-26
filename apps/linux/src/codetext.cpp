#include "codetext.h"

#include "photolibrary.h"

#include <QClipboard>
#include <QDesktopServices>
#include <QGuiApplication>
#include <QSyntaxHighlighter>
#include <QTextCharFormat>
#include <QTextDocument>

#include <algorithm>
#include <utility>
#include <vector>

using namespace Qt::StringLiterals;

namespace {

// Keeps the number of a character off the letters beside it.
constexpr char16_t kThinSpace = u'\u2009';

// The page as Qt opens it. Invalid if that is another than the one the code leads to: Qt only escapes more characters.
QUrl opened(const QString &site, const QString &address)
{
    const QUrl url(address);
    const QByteArray encoded = url.toEncoded();
    const bool isSame = encoded.startsWith(site.toUtf8())
                        && QByteArray::fromPercentEncoding(encoded) == QByteArray::fromPercentEncoding(address.toUtf8());
    return isSame ? url : QUrl();
}

} // namespace

// Sets parts of the text off, which stays plain text whatever is in it.
class CodeText::Marks : public QSyntaxHighlighter
{
public:
    struct Part
    {
        qsizetype start;
        qsizetype end;
        bool isHost;
    };

    Marks()
        : QSyntaxHighlighter(static_cast<QObject *>(nullptr))
    {
    }

    std::vector<Part> parts;
    QColor strong;
    QColor mark;

protected:
    void highlightBlock(const QString &text) override
    {
        const qsizetype begin = currentBlock().position();
        for (const Part &part : parts) {
            const qsizetype start = std::max<qsizetype>(part.start - begin, 0);
            const qsizetype end = std::min(part.end - begin, text.size());
            if (start >= end)
                continue;
            QTextCharFormat format;
            if (part.isHost) {
                format.setForeground(strong);
                format.setFontWeight(QFont::Bold);
            } else {
                format.setBackground(mark);
            }
            setFormat(int(start), int(end - start), format);
        }
    }
};

CodeText::CodeText(QObject *parent)
    : QObject(parent)
    , m_marks(std::make_unique<Marks>())
{
}

CodeText::~CodeText() = default;

QString CodeText::code() const
{
    return m_code;
}

void CodeText::setCode(const QString &code)
{
    if (m_code == code)
        return;
    m_code = code;
    const elea::bridge::CodeReading reading = elea::bridge::read_code(toRust(code.toUtf8()));
    const QString before = toQString(reading.before);
    m_host = toQString(reading.host);
    m_foreign = reading.foreign;
    m_shown = before + m_host + toQString(reading.after);
    m_address = reading.is_address ? opened(before + m_host, m_shown) : QUrl();
    m_marks->parts.clear();
    if (leads()) {
        m_shown = QString::fromUtf8(m_address.toEncoded());
        m_marks->parts.push_back({before.size(), before.size() + m_host.size(), true});
    } else {
        m_host.clear();
        m_foreign = false;
        m_shown.clear();
        for (const elea::bridge::CodePiece &piece : reading.pieces) {
            const qsizetype start = m_shown.size();
            const QString text = toQString(piece.text);
            m_shown += piece.hidden ? kThinSpace + text + kThinSpace : text;
            if (piece.hidden)
                m_marks->parts.push_back({start, m_shown.size(), false});
        }
    }
    emit codeChanged();
    m_marks->rehighlight();
}

bool CodeText::leads() const
{
    return m_address.isValid();
}

QString CodeText::host() const
{
    return m_host;
}

bool CodeText::isForeign() const
{
    return m_foreign;
}

QString CodeText::shown() const
{
    return m_shown;
}

QQuickTextDocument *CodeText::document() const
{
    return m_document;
}

void CodeText::setDocument(QQuickTextDocument *document)
{
    if (m_document == document)
        return;
    m_document = document;
    m_marks->setDocument(document != nullptr ? document->textDocument() : nullptr);
    emit documentChanged();
}

QColor CodeText::strong() const
{
    return m_marks->strong;
}

void CodeText::setStrong(const QColor &strong)
{
    if (std::exchange(m_marks->strong, strong) == strong)
        return;
    m_marks->rehighlight();
    emit colorsChanged();
}

QColor CodeText::mark() const
{
    return m_marks->mark;
}

void CodeText::setMark(const QColor &mark)
{
    if (std::exchange(m_marks->mark, mark) == mark)
        return;
    m_marks->rehighlight();
    emit colorsChanged();
}

void CodeText::copy() const
{
    QGuiApplication::clipboard()->setText(leads() ? m_shown : m_code);
}

void CodeText::open() const
{
    if (leads())
        QDesktopServices::openUrl(m_address);
}
