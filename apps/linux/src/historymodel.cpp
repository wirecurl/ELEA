#include "historymodel.h"

#include "datetexts.h"

#include <QDateTime>
#include <QLocale>

using namespace Qt::StringLiterals;

QHash<int, QByteArray> HistoryModel::roleNames() const
{
    return {{TitleRole, "title"}, {DetailRole, "detail"}, {SavedRole, "saved"}, {PictureRole, "picture"},
            {CurrentRole, "current"}, {UsableRole, "usable"}, {StepRole, "isStep"}, {StepsRole, "steps"}, {OpenRole, "open"},
            {KeptAsRole, "keptAs"}, {KeepableRole, "keepable"}};
}

void HistoryModel::setOpen(int, bool)
{
}

QString HistoryModel::suggestedName(int) const
{
    return {};
}

bool HistoryModel::keep(int, const QString &)
{
    return false;
}

QString HistoryModel::detailOf(const QString &author, qint64 savedAt, bool isUndone)
{
    QStringList detail{author.isEmpty() ? tr("Somebody who has left") : author, savedText(savedAt)};
    if (isUndone)
        detail.append(tr("undone since"));
    return detail.join(u" · "_s);
}
