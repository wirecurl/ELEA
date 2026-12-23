#include "stackassets.h"

#include <utility>

StackAssets::StackAssets(QObject *parent)
    : Assets(parent)
{
}

QList<qint64> StackAssets::keys() const
{
    return m_keys;
}

int StackAssets::keyPhoto() const
{
    return indexOfKey(m_keyPhoto);
}

void StackAssets::open(Assets *view, qint64 photo)
{
    const elea::bridge::Stack stack = view ? view->stackOf(photo) : elea::bridge::Stack{{}, -1};
    QList<qint64> keys;
    keys.reserve(qsizetype(stack.photos.size()));
    for (const elea::bridge::AssetRow &row : stack.photos)
        keys.append(row.key);
    m_keyPhoto = stack.key_photo;
    useLibrary(view ? view->library() : nullptr);
    const bool changed = std::exchange(m_keys, keys) != keys;
    setRows(stack.photos);
    if (changed)
        emit keysChanged();
}
