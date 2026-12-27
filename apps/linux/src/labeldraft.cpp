#include "labeldraft.h"

#include <QLocale>

#include <algorithm>
#include <utility>

using namespace Qt::StringLiterals;

int LabelDraft::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_keywords.size());
}

QVariant LabelDraft::data(const QModelIndex &index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid))
        return {};
    const Keyword &keyword = m_keywords[index.row()];
    switch (role) {
    case NameRole: return keyword.name;
    case MarkRole: return state(keyword);
    case NoteRole: return note(keyword);
    default: return {};
    }
}

QHash<int, QByteArray> LabelDraft::roleNames() const
{
    return {{NameRole, "name"}, {MarkRole, "mark"}, {NoteRole, "note"}};
}

int LabelDraft::photos() const
{
    return m_photos;
}

int LabelDraft::stars() const
{
    return m_stars.value_or(common().value_or(-1));
}

QString LabelDraft::starsNote() const
{
    if (m_shares.size() < 2)
        return {};
    if (m_stars)
        return tr("Then holds for all %1.").arg(QLocale().toString(m_photos));
    QStringList shares;
    for (const auto &[stars, count] : m_shares)
        shares.append(tr("%1 %2", "stars, then on how many").arg(stars > 0 ? tr("%Ln star(s)", nullptr, stars) : tr("no stars"), share(count)));
    return QLocale().createSeparatedList(shares);
}

QStringList LabelDraft::keywords() const
{
    QStringList names;
    for (const Keyword &keyword : m_keywords)
        names.append(keyword.name);
    return names;
}

bool LabelDraft::changes() const
{
    const elea::bridge::LabelChange change = this->change();
    return change.rates || !change.add.empty() || !change.remove.empty();
}

void LabelDraft::read(const QList<qint64> &keys)
{
    m_keys = keys;
    elea::bridge::LabelShares shares{};
    try {
        if (m_library)
            shares = m_library->bridge().label_shares(toRust(toKeys(keys)));
    } catch (const rust::Error &) {
        // As in PhotoLibrary::albums().
    }
    setShares(shares);
}

void LabelDraft::setShares(const elea::bridge::LabelShares &shares)
{
    beginResetModel();
    m_photos = int(shares.photos);
    m_stars.reset();
    m_shares.clear();
    for (const elea::bridge::StarsShare &share : shares.stars)
        m_shares.append({share.stars, int(share.count)});
    m_keywords.clear();
    for (const elea::bridge::KeywordShare &share : shares.keywords)
        m_keywords.append({toQString(share.name), int(share.count), {}});
    endResetModel();
    emit changed();
}

void LabelDraft::chooseStars(int stars, bool unrated)
{
    if (stars > 0)
        m_stars = stars;
    else if (unrated || this->stars() != 0)
        m_stars = 0;
    else
        m_stars.reset();
    emit changed();
}

void LabelDraft::toggle(int row)
{
    if (row < 0 || row >= m_keywords.size())
        return;
    Keyword &keyword = m_keywords[row];
    if (keyword.count == 0) {
        beginRemoveRows({}, row, row);
        m_keywords.removeAt(row);
        endRemoveRows();
        emit changed();
        return;
    }
    if (!keyword.belongs)
        keyword.belongs = keyword.count < m_photos;
    else if (*keyword.belongs)
        keyword.belongs = false;
    else
        keyword.belongs.reset();
    emit dataChanged(index(row), index(row), {MarkRole, NoteRole});
    emit changed();
}

void LabelDraft::add(const QString &keyword)
{
    const int row = rowCount();
    beginInsertRows({}, row, row);
    m_keywords.append({keyword, 0, true});
    endInsertRows();
    emit changed();
}

QVariant LabelDraft::save() const
{
    return m_library ? m_library->relabel(m_keys, change()) : QVariant();
}

elea::bridge::LabelChange LabelDraft::change() const
{
    elea::bridge::LabelChange change{};
    change.rates = m_stars && m_stars != common();
    change.stars = std::uint8_t(m_stars.value_or(0));
    for (const Keyword &keyword : m_keywords) {
        if (!keyword.belongs)
            continue;
        const QByteArray name = keyword.name.toUtf8();
        auto &names = *keyword.belongs ? change.add : change.remove;
        names.push_back(rust::String(name.constData(), size_t(name.size())));
    }
    return change;
}

std::optional<int> LabelDraft::common() const
{
    return m_shares.size() == 1 ? std::optional(m_shares.first().first) : std::nullopt;
}

Qt::CheckState LabelDraft::state(const Keyword &keyword) const
{
    if (keyword.belongs)
        return *keyword.belongs ? Qt::Checked : Qt::Unchecked;
    return keyword.count < m_photos ? Qt::PartiallyChecked : Qt::Checked;
}

QString LabelDraft::note(const Keyword &keyword) const
{
    if (keyword.belongs == false)
        return tr("taken off everywhere");
    // Of a single photo it goes without saying.
    if (m_photos == 1)
        return {};
    if (keyword.belongs == true)
        return tr("all %1 get it").arg(QLocale().toString(m_photos));
    return keyword.count == m_photos ? tr("on all %1").arg(QLocale().toString(m_photos)) : share(keyword.count);
}

QString LabelDraft::share(int count) const
{
    return tr("on %1 of %2").arg(QLocale().toString(count), QLocale().toString(m_photos));
}
