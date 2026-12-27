#include "keywordoffer.h"

#include "people.h"
#include "photolibrary.h"

#include <QSet>

#include <utility>

namespace {

constexpr qsizetype kOffered = 6;

// As the server compares keywords; empty for what cannot be one.
QString keyOf(const QString &text)
{
    return toQString(elea::bridge::keyword(toRust(text.toUtf8())).key);
}

} // namespace

KeywordOffer::KeywordOffer(QObject *parent)
    : QObject(parent)
{
}

QStringList KeywordOffer::used() const
{
    return m_used;
}

void KeywordOffer::setUsed(const QStringList &used)
{
    if (m_used == used)
        return;
    m_used = used;
    update();
}

QStringList KeywordOffer::taken() const
{
    return m_taken;
}

void KeywordOffer::setTaken(const QStringList &taken)
{
    if (m_taken == taken)
        return;
    m_taken = taken;
    update();
}

QString KeywordOffer::typed() const
{
    return m_typed;
}

void KeywordOffer::setTyped(const QString &typed)
{
    if (m_typed == typed)
        return;
    m_typed = typed;
    update();
}

QStringList KeywordOffer::known() const
{
    return m_known;
}

QString KeywordOffer::fresh() const
{
    return m_fresh;
}

QString KeywordOffer::whole() const
{
    return m_whole;
}

void KeywordOffer::update()
{
    const elea::bridge::Keyword keyword = elea::bridge::keyword(toRust(m_typed.toUtf8()));
    const QString key = toQString(keyword.key);
    const QString wanted = People::fold(m_typed);
    QSet<QString> taken;
    for (const QString &name : std::as_const(m_taken))
        taken.insert(keyOf(name));
    m_known.clear();
    m_whole.clear();
    for (const QString &name : std::as_const(m_used)) {
        const QString other = keyOf(name);
        if (taken.contains(other))
            continue;
        if (!key.isEmpty() && other == key) {
            m_whole = name;
            m_known.prepend(name);
        } else if (People::fold(name).contains(wanted)) {
            m_known.append(name);
        }
    }
    m_known = m_known.first(std::min(m_known.size(), kOffered));
    m_fresh = m_whole.isEmpty() && !taken.contains(key) ? toQString(keyword.name) : QString();
    if (m_whole.isEmpty())
        m_whole = m_fresh;
    emit changed();
}
