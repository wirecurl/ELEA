#include "eyetool.h"

#include <QColorSpace>
#include <QImage>
#include <QThreadPool>
#include <QVariantMap>

#include <memory>
#include <utility>

using namespace Qt::StringLiterals;

namespace {

QVariantList toList(const rust::Vec<elea::bridge::EyeMark> &marks, qreal scaling)
{
    QVariantList list;
    for (const elea::bridge::EyeMark &mark : marks) {
        list.append(QVariantMap{{u"seen"_s, mark.is_seen},
                                {u"place"_s, QPointF(mark.x, mark.y) * scaling},
                                {u"reach"_s, mark.radius * scaling}});
    }
    return list;
}

} // namespace

EyeTool::EyeTool(QObject *parent)
    : QObject(parent)
    , m_tool(elea::bridge::new_eye_tool())
{
}

PhotoEditor *EyeTool::editor() const
{
    return m_editor;
}

void EyeTool::setEditor(PhotoEditor *editor)
{
    if (m_editor == editor)
        return;
    if (m_editor)
        m_editor->disconnect(this);
    m_editor = editor;
    if (m_editor) {
        connect(m_editor, &PhotoEditor::changed, this, &EyeTool::follow);
        connect(m_editor, &PhotoEditor::opened, this, &EyeTool::forget);
        connect(m_editor, &PhotoEditor::leapt, this, [this] {
            m_tool->let_go();
            follow();
        });
    }
    forget();
}

FullPicture *EyeTool::picture() const
{
    return m_picture;
}

void EyeTool::setPicture(FullPicture *picture)
{
    if (m_picture == picture)
        return;
    if (m_picture)
        m_picture->disconnect(this);
    m_picture = picture;
    if (m_picture)
        connect(m_picture, &FullPicture::changed, this, &EyeTool::search);
    emit changed();
    search();
}

// Another photo, or none.
void EyeTool::forget()
{
    m_tool->forget();
    follow();
}

void EyeTool::follow()
{
    lay();
    emit changed();
    if (std::exchange(m_searching, isSearching()) != isSearching())
        emit searchingChanged();
    search();
}

void EyeTool::lay()
{
    const bool isSeen = m_editor && m_active && m_scaling > 0;
    const auto marks = isSeen ? m_tool->marks(m_editor->settings(), m_scaling) : elea::bridge::EyeMarks{};
    m_marks = toList(marks.eyes, m_scaling);
    m_searched = toList(marks.searched, m_scaling);
}

// One after the other: whether a pupil is corrected already is known once the one before was found.
void EyeTool::search()
{
    PhotoLibrary *library = m_editor ? m_editor->library() : nullptr;
    const auto room = m_editor ? m_editor->darkroom()->room() : nullptr;
    if (m_busy || !library || !room)
        return;
    const auto task = std::make_shared<const rust::Box<elea::bridge::EyeTask>>(m_tool->task());
    if (!(*task)->is_due())
        return;
    QImage file;
    if ((*task)->needs_file()) {
        const auto status = m_picture ? m_picture->status() : FullPicture::Status::Failed;
        if (status == FullPicture::Status::None || status == FullPicture::Status::Loading)
            return;
        file = m_picture ? m_picture->image() : QImage();
        if (status != FullPicture::Status::Ready || QSizeF(file.size()) != m_editor->photo()) {
            change([](elea::bridge::EyeTool &tool, elea::bridge::Editor &editor) { tool.go_without_file(editor); });
            return;
        }
        // The other one comes in a moment.
        if (file.colorSpace() != QColorSpace(m_editor->isWide() ? QColorSpace::DisplayP3 : QColorSpace::SRgb))
            return;
    }
    m_busy = true;
    library->workers().start([library, self = QPointer<EyeTool>(this), room, task, file] {
        const auto answer = std::make_shared<const rust::Box<elea::bridge::EyeAnswer>>(
            file.isNull() ? (*task)->run(**room)
                          : (*task)->run_in_file({file.constBits(), size_t(file.sizeInBytes())},
                                                 quint32(file.width()), quint32(file.height())));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, answer] {
                if (!self)
                    return;
                self->m_busy = false;
                self->change([&](elea::bridge::EyeTool &tool, elea::bridge::Editor &editor) {
                    tool.take(editor, **answer);
                });
            },
            Qt::QueuedConnection);
    });
}

bool EyeTool::isActive() const
{
    return m_active;
}

void EyeTool::setActive(bool active)
{
    if (m_active == active)
        return;
    m_active = active;
    follow();
}

qreal EyeTool::scaling() const
{
    return m_scaling;
}

void EyeTool::setScaling(qreal scaling)
{
    if (m_scaling == scaling)
        return;
    m_scaling = scaling;
    lay();
    emit changed();
}

int EyeTool::most()
{
    return int(elea::bridge::most_eyes());
}

QVariantList EyeTool::marks() const
{
    return m_marks;
}

QVariantList EyeTool::searched() const
{
    return m_searched;
}

int EyeTool::chosen() const
{
    return m_editor ? m_tool->chosen(m_editor->settings()) : -1;
}

bool EyeTool::isSearching() const
{
    return m_tool->is_searching();
}

bool EyeTool::needsFile() const
{
    return m_tool->needs_file();
}

bool EyeTool::showsMarks() const
{
    return m_tool->shows();
}

void EyeTool::setShowsMarks(bool shows)
{
    m_tool->set_shows(shows);
    emit changed();
}

EyeTool::Notice EyeTool::notice() const
{
    switch (m_tool->notice()) {
    case elea::bridge::EyeNotice::NoPupil:
        return Notice::NoPupil;
    case elea::bridge::EyeNotice::Full:
        return Notice::Full;
    default:
        return Notice::Nothing;
    }
}

void EyeTool::choose(int index)
{
    if (index < 0)
        return;
    m_tool->choose(std::uint32_t(index));
    follow();
}

void EyeTool::remove(bool goesOn)
{
    change([goesOn](elea::bridge::EyeTool &tool, elea::bridge::Editor &editor) { tool.remove(editor, goesOn); });
}

bool EyeTool::dropLast()
{
    if (!m_tool->drop_last())
        return false;
    follow();
    return true;
}

EyeTool::Under EyeTool::under(QPointF at) const
{
    if (!m_editor || m_scaling <= 0)
        return Under::Outside;
    const QPointF point = at / m_scaling;
    switch (m_tool->under(m_editor->settings(), point.x(), point.y(), m_scaling)) {
    case elea::bridge::Under::Photo:
        return Under::Photo;
    case elea::bridge::Under::Mark:
        return Under::Mark;
    default:
        return Under::Outside;
    }
}

bool EyeTool::press(QPointF at)
{
    if (!m_editor || m_scaling <= 0)
        return false;
    const QPointF point = at / m_scaling;
    const bool isHeld = m_tool->press(m_editor->settings(), point.x(), point.y(), m_scaling);
    follow();
    return isHeld;
}

void EyeTool::goTo(QPointF at)
{
    if (m_scaling <= 0)
        return;
    const QPointF point = at / m_scaling;
    m_tool->go_to(point.x(), point.y());
    follow();
}

void EyeTool::release(bool keeps)
{
    if (!m_editor)
        return;
    if (keeps)
        m_tool->release(m_editor->settings());
    else
        m_tool->cancel();
    follow();
}
