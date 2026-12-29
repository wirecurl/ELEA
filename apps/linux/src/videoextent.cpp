#include "videoextent.h"

#include "photolibrary.h"

VideoExtent::VideoExtent(const elea::bridge::VideoExtent &extent)
    : m_start(qint64(extent.start_ms))
    , m_end(qint64(extent.end_ms))
    , m_made(toQString(extent.made))
    , m_isWhole(extent.is_whole)
{
}

VideoExtent VideoExtent::whole()
{
    VideoExtent extent;
    extent.m_isWhole = true;
    return extent;
}

elea::bridge::VideoExtent VideoExtent::toBridge() const
{
    return {std::uint64_t(m_start), std::uint64_t(m_end), m_made.toStdString(), m_isWhole};
}
