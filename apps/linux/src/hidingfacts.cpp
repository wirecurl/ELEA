#include "hidingfacts.h"

#include "librarycall.h"

HidingFacts::HidingFacts(QObject *parent)
    : QObject(parent)
{
}

PhotoLibrary *HidingFacts::library() const
{
    return m_library;
}

void HidingFacts::setLibrary(PhotoLibrary *library)
{
    if (m_library == library)
        return;
    m_library = library;
    emit libraryChanged();
}

HidingFacts::State HidingFacts::state() const
{
    return m_state;
}

int HidingFacts::along() const
{
    return m_along;
}

int HidingFacts::shared() const
{
    return m_shared;
}

int HidingFacts::leaving() const
{
    return m_leaving;
}

void HidingFacts::ask(const QList<qint64> &keys)
{
    if (!m_library)
        return;
    const int asked = ++m_asked;
    m_state = State::Asking;
    m_along = m_shared = m_leaving = 0;
    emit changed();
    askLibrary(m_library.data(), this,
               [keys = toKeys(keys)](const elea::bridge::Library &library) { return library.hiding_facts(toRust(keys)); },
               [asked](HidingFacts *self, const elea::bridge::HidingFacts &facts) {
                   if (asked != self->m_asked)
                       return;
                   if (facts.error == elea::bridge::ErrorKind::None) {
                       self->m_state = State::Told;
                       self->m_along = int(facts.along);
                       self->m_shared = int(facts.shared);
                       self->m_leaving = int(facts.leaving_albums);
                   } else {
                       self->m_state = State::Failed;
                   }
                   emit self->changed();
               });
}
