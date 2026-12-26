#include "phototext.h"

#include "librarycall.h"

#include <QClipboard>
#include <QDesktopServices>
#include <QFont>
#include <QGuiApplication>
#include <QStyleHints>
#include <QTextLayout>
#include <QUrl>

#include <algorithm>
#include <cmath>
#include <optional>
#include <vector>

using namespace Qt::StringLiterals;

namespace {

// So long that nothing is asked about photos that are only passed by.
constexpr int kLook = 250;
constexpr size_t kKept = 12;
// How far beside a word it is still pointed at.
constexpr qreal kSlack = 3;
constexpr int kMeasuredAt = 100;

// How far each UTF-16 unit of a word reaches; one inside a letter as far as the letter.
std::vector<double> reachesOf(const QString &word, const QFont &font)
{
    QTextLayout layout(word, font);
    QTextOption option;
    option.setWrapMode(QTextOption::NoWrap);
    layout.setTextOption(option);
    layout.beginLayout();
    QTextLine line = layout.createLine();
    line.setLineWidth(1e6);
    layout.endLayout();
    std::vector<double> reaches;
    reaches.reserve(size_t(word.size()));
    for (int unit = 1; unit <= word.size(); ++unit) {
        int end = unit;
        while (end < word.size() && !layout.isValidCursorPosition(end))
            ++end;
        reaches.push_back(std::abs(line.cursorToX(end) - line.cursorToX(0)));
    }
    return reaches;
}

QVariantMap toMap(const elea::bridge::Strip &strip)
{
    return {{u"x"_s, strip.x - strip.width / 2},
            {u"y"_s, strip.y - strip.height / 2},
            {u"width"_s, strip.width},
            {u"height"_s, strip.height},
            {u"turn"_s, strip.turn}};
}

QVariantList toList(const rust::Vec<elea::bridge::Strip> &strips)
{
    QVariantList list;
    for (const elea::bridge::Strip &strip : strips)
        list.append(toMap(strip));
    return list;
}

} // namespace

struct PhotoText::Sheet
{
    Lines lines;
    rust::Box<elea::bridge::TextSheet> text;
};

PhotoText::PhotoText(QQuickItem *parent)
    : QQuickItem(parent)
{
    setAcceptedMouseButtons(Qt::LeftButton | Qt::RightButton);
    m_delay.setSingleShot(true);
    m_delay.setInterval(kLook);
    connect(&m_delay, &QTimer::timeout, this, &PhotoText::fetch);
}

PhotoText::~PhotoText() = default;

PhotoLibrary *PhotoText::library() const
{
    return m_library;
}

void PhotoText::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    if (m_library)
        disconnect(m_library, nullptr, this, nullptr);
    m_library = library;
    if (library) {
        // The photo may have been edited, or read by now.
        connect(library, &PhotoLibrary::changed, this, [this] {
            for (Entry &entry : m_shelf)
                entry.stale = true;
            look();
        });
        connect(library, &PhotoLibrary::problemChanged, this, [this] {
            if (m_library->problem() == PhotoLibrary::Problem::None)
                look();
        });
        connect(library, &PhotoLibrary::accountChanged, this, &PhotoText::forget);
    }
    emit libraryChanged();
    forget();
}

qint64 PhotoText::key() const
{
    return m_reading.key;
}

void PhotoText::setKey(qint64 key)
{
    read({key, m_reading.find, m_reading.original});
}

QString PhotoText::find() const
{
    return m_reading.find;
}

void PhotoText::setFind(const QString &find)
{
    read({m_reading.key, find, m_reading.original});
}

bool PhotoText::original() const
{
    return m_reading.original;
}

void PhotoText::setOriginal(bool original)
{
    read({m_reading.key, m_reading.find, original});
}

QRectF PhotoText::photo() const
{
    return m_photo;
}

void PhotoText::setPhoto(const QRectF &photo)
{
    if (m_photo == photo)
        return;
    const auto aspect = [](const QRectF &rect) { return rect.height() > 0 ? rect.width() / rect.height() : 0; };
    // Zooming reckons the proportions anew each time, the last digits apart.
    const bool reshaped = std::abs(aspect(m_photo) - aspect(photo)) > 1e-4;
    m_photo = photo;
    emit photoChanged();
    if (reshaped)
        lay();
}

bool PhotoText::readable() const
{
    return m_readable;
}

void PhotoText::setReadable(bool readable)
{
    if (m_readable == readable)
        return;
    m_readable = readable;
    emit readableChanged();
    if (!readable)
        clearSelection();
}

bool PhotoText::there() const
{
    return std::ranges::any_of(m_shelf, [this](const Entry &entry) {
        return entry.reading.key == m_reading.key && entry.written.sheet && !entry.written.sheet->text->is_empty();
    });
}

bool PhotoText::hasCodes() const
{
    return std::ranges::any_of(m_shelf, [this](const Entry &entry) {
        return entry.reading.key == m_reading.key && entry.written.codes && !entry.written.codes->empty();
    });
}

QString PhotoText::text() const
{
    return m_sheet ? toQString(m_sheet->text->whole_text()) : QString();
}

QVariantList PhotoText::lines() const
{
    return m_lines;
}

QVariantList PhotoText::found() const
{
    return m_found;
}

QVariantList PhotoText::links() const
{
    return m_links;
}

QVariantList PhotoText::codes() const
{
    return m_codes;
}

QVariantList PhotoText::selected() const
{
    return m_selected;
}

bool PhotoText::hasSelection() const
{
    return !m_selected.isEmpty();
}

std::shared_ptr<PhotoText::Sheet> PhotoText::sheetOf(const Lines &lines, const QFont &font)
{
    auto sheet = std::make_shared<Sheet>(Sheet{lines, elea::bridge::new_text_sheet(lines)});
    QFont measured = font;
    measured.setPixelSize(kMeasuredAt);
    const rust::Vec<rust::String> words = sheet->text->words();
    for (size_t i = 0; i < words.size(); ++i) {
        const std::vector<double> reaches = reachesOf(toQString(words[i]), measured);
        sheet->text->measure(i, rust::Slice<const double>(reaches.data(), reaches.size()));
    }
    return sheet;
}

void PhotoText::read(const Reading &reading)
{
    if (m_reading == reading)
        return;
    m_reading = reading;
    clearSelection();
    emit readingChanged();
    look();
}

// Shows what is known of the text, and asks for it when that is nothing or may be another by now.
void PhotoText::look()
{
    const auto entry = std::ranges::find(m_shelf, m_reading, &Entry::reading);
    const bool known = entry != m_shelf.end();
    const Written written = known ? entry->written : Written();
    if (m_sheet != written.sheet || m_codesRead != written.codes) {
        m_sheet = written.sheet;
        m_codesRead = written.codes;
        lay();
    }
    emit textChanged();
    ++m_generation;
    if (m_reading.key >= 0 && m_library && (!known || entry->stale))
        m_delay.start();
    else
        m_delay.stop();
}

void PhotoText::fetch()
{
    if (!m_library)
        return;
    const auto ask = [reading = m_reading, find = m_reading.find.toUtf8(),
                      font = QGuiApplication::font()](const elea::bridge::Library &bridge) {
        Written written;
        // What cannot be had now, as offline or from a server that reads no text, is left out.
        try {
            written.sheet = sheetOf(bridge.text(reading.key, toRust(find), reading.original), font);
        } catch (const rust::Error &) {
        }
        try {
            written.codes = std::make_shared<const Codes>(bridge.codes(reading.key, reading.original));
        } catch (const rust::Error &) {
        }
        return written;
    };
    askLibrary(m_library, this, ask, [generation = m_generation](PhotoText *self, const Written &written) {
        if (self->m_generation == generation)
            self->take(written);
    });
}

void PhotoText::setLines(const Lines &lines, const std::optional<Codes> &codes)
{
    m_delay.stop();
    ++m_generation;
    take({sheetOf(lines, QGuiApplication::font()), codes ? std::make_shared<const Codes>(*codes) : nullptr});
}

void PhotoText::take(const Written &written)
{
    if (!written.sheet && !written.codes)
        return;
    Written now = written;
    const auto entry = std::ranges::find(m_shelf, m_reading, &Entry::reading);
    if (entry != m_shelf.end()) {
        const Written &before = entry->written;
        // What is the same stays, and with it what is selected of the text.
        if (!now.sheet || (before.sheet && std::ranges::equal(before.sheet->lines, now.sheet->lines)))
            now.sheet = before.sheet;
        if (!now.codes || (before.codes && std::ranges::equal(*before.codes, *now.codes)))
            now.codes = before.codes;
        m_shelf.erase(entry);
    }
    m_shelf.push_back({m_reading, now, !written.sheet || !written.codes});
    if (m_shelf.size() > kKept)
        m_shelf.pop_front();
    if (m_sheet == now.sheet && m_codesRead == now.codes)
        return;
    m_sheet = now.sheet;
    m_codesRead = now.codes;
    lay();
    emit textChanged();
}

// Another account may have another photo by the same key.
void PhotoText::forget()
{
    m_shelf.clear();
    look();
}

void PhotoText::lay()
{
    m_lines.clear();
    m_found.clear();
    m_links.clear();
    m_codes.clear();
    const bool hasPlace = m_photo.width() > 0 && m_photo.height() > 0;
    if (m_codesRead && hasPlace) {
        for (const elea::bridge::PlacedCode &code : elea::bridge::place_codes(*m_codesRead, m_photo.width() / m_photo.height())) {
            QVariantMap entry = toMap(code.strip);
            entry.insert(u"text"_s, toQString(code.text));
            m_codes.append(entry);
        }
    }
    if (m_sheet && hasPlace) {
        m_sheet->text->lay_on(m_photo.width() / m_photo.height());
        m_lines = toList(m_sheet->text->lines());
        m_found = toList(m_sheet->text->found());
        for (const elea::bridge::SheetLink &link : m_sheet->text->links()) {
            QVariantMap entry = toMap(link.strip);
            entry.insert(u"text"_s, toQString(link.text));
            entry.insert(u"address"_s, toQString(link.address));
            m_links.append(entry);
        }
    }
    emit placed();
    updateSelected();
}

void PhotoText::updateSelected()
{
    QVariantList selected = m_sheet ? toList(m_sheet->text->selected()) : QVariantList();
    if (m_selected == selected)
        return;
    m_selected = std::move(selected);
    emit selectedChanged();
}

void PhotoText::selectAll()
{
    if (!m_sheet || !m_readable)
        return;
    m_sheet->text->select_all();
    updateSelected();
}

void PhotoText::clearSelection()
{
    if (m_sheet)
        m_sheet->text->clear();
    m_dragging = false;
    m_presses = 0;
    updateSelected();
}

void PhotoText::copySelected() const
{
    if (hasSelection())
        QGuiApplication::clipboard()->setText(toQString(m_sheet->text->selected_text()));
}

void PhotoText::copyAll() const
{
    if (m_sheet && !m_sheet->text->is_empty())
        QGuiApplication::clipboard()->setText(text());
}

void PhotoText::copyAddress(const QString &address)
{
    const QUrl url(address);
    const bool page = url.scheme().startsWith("http"_L1);
    QGuiApplication::clipboard()->setText(page ? address : url.path(QUrl::FullyDecoded));
}

void PhotoText::open(const QString &address)
{
    const QUrl url(address, QUrl::StrictMode);
    static const QStringList schemes{u"http"_s, u"https"_s, u"mailto"_s, u"tel"_s};
    if (url.isValid() && schemes.contains(url.scheme()))
        QDesktopServices::openUrl(url);
}

QPointF PhotoText::spotAt(const QPointF &point) const
{
    return (point - m_photo.topLeft()) / m_photo.width();
}

qreal PhotoText::slack() const
{
    return kSlack / m_photo.width();
}

bool PhotoText::contains(const QPointF &point) const
{
    if (!m_readable || !m_sheet || m_photo.width() <= 0)
        return false;
    const QPointF spot = spotAt(point);
    return m_sheet->text->is_on_word(spot.x(), spot.y(), slack());
}

QString PhotoText::linkAt(const QPointF &point) const
{
    if (!contains(point))
        return {};
    const QPointF spot = spotAt(point);
    return toQString(m_sheet->text->link_at(spot.x(), spot.y(), slack()));
}

void PhotoText::mousePressEvent(QMouseEvent *event)
{
    // A finger on the text moves and zooms the photo.
    if (event->device()->type() == QInputDevice::DeviceType::TouchScreen || !contains(event->position())) {
        event->ignore();
        return;
    }
    const QPointF spot = spotAt(event->position());
    const QString link = linkAt(event->position());
    if (event->button() == Qt::RightButton) {
        emit menuRequested(event->position(), link);
        return;
    }
    const QStyleHints *hints = QGuiApplication::styleHints();
    const bool again = m_presses > 0 && event->timestamp() - m_pressedAt <= ulong(hints->mouseDoubleClickInterval())
                       && (event->position() - m_pressPosition).manhattanLength() <= hints->startDragDistance();
    const bool extends = event->modifiers().testFlag(Qt::ShiftModifier);
    m_presses = again && !extends ? m_presses + 1 : 1;
    m_pressedAt = event->timestamp();
    m_pressPosition = event->position();
    m_pressedLink = extends ? QString() : link;
    m_dragging = false;
    elea::bridge::TextSheet &text = *m_sheet->text;
    if (extends)
        text.extend(spot.x(), spot.y());
    else if (m_presses == 1)
        text.begin(spot.x(), spot.y());
    else if (m_presses == 2)
        text.select_word(spot.x(), spot.y());
    else
        text.select_row(spot.x(), spot.y());
    updateSelected();
}

void PhotoText::mouseMoveEvent(QMouseEvent *event)
{
    if (!m_sheet || m_presses != 1 || !event->buttons().testFlag(Qt::LeftButton))
        return;
    const qreal far = (event->position() - m_pressPosition).manhattanLength();
    if (!m_dragging && far < QGuiApplication::styleHints()->startDragDistance())
        return;
    m_dragging = true;
    const QPointF spot = spotAt(event->position());
    m_sheet->text->extend(spot.x(), spot.y());
    updateSelected();
}

void PhotoText::mouseReleaseEvent(QMouseEvent *event)
{
    // The end of a selection is no click on the link it began on.
    const bool clicked = !std::exchange(m_dragging, false) && m_presses == 1;
    if (event->button() == Qt::LeftButton && clicked && !m_pressedLink.isEmpty())
        open(m_pressedLink);
}

// The press before it is counted.
void PhotoText::mouseDoubleClickEvent(QMouseEvent *event)
{
    event->accept();
}

void PhotoText::mouseUngrabEvent()
{
    m_dragging = false;
}
