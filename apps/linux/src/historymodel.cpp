#include "historymodel.h"

#include "datetexts.h"

#include <QDateTime>
#include <QLocale>

using namespace Qt::StringLiterals;

QHash<int, QByteArray> HistoryModel::roleNames() const
{
    return {{TitleRole, "title"}, {DetailRole, "detail"}, {SavedRole, "saved"}, {PictureRole, "picture"},
            {CurrentRole, "current"}, {UsableRole, "usable"}, {StepRole, "isStep"}, {StepsRole, "steps"}, {OpenRole, "open"}};
}

void HistoryModel::setOpen(int, bool)
{
}

QString HistoryModel::detailOf(const QString &author, qint64 savedAt, bool isUndone)
{
    QStringList detail{author.isEmpty() ? tr("Somebody who has left") : author, savedText(savedAt)};
    if (isUndone)
        detail.append(tr("undone since"));
    return detail.join(u" · "_s);
}
