#pragma once

#include "photolibrary.h"

#include <QByteArray>
#include <QColor>
#include <QFile>
#include <QJsonDocument>
#include <QJsonObject>
#include <QStringLiteral>

// Some light behind a photo with every hue in it, as the camera of the shared examples would have it. Its codes are close
// together: half of one, which the graphics card may round the other way, then changes little.
inline rust::Box<elea::bridge::SensorLight> sensorLight(int width, int height)
{
    rust::Vec<std::uint8_t> codes;
    codes.reserve(size_t(width) * size_t(height) * 4);
    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            const QColor color = QColor::fromHsv(x * 359 / width, y * 80 / height, 130 + (x + 2 * y) % 90);
            for (const int code : {color.red(), color.green(), color.blue(), 255})
                codes.push_back(std::uint8_t(code));
        }
    }
    QFile file(QStringLiteral(ELEA_RAW_CASES));
    const QByteArray cases = file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray();
    const QJsonObject camera = QJsonDocument::fromJson(cases).object()[QStringLiteral("rendering")].toObject();
    const QByteArray rendering = QJsonDocument(camera).toJson();
    return elea::bridge::new_sensor_light(std::uint32_t(width), std::uint32_t(height), std::move(codes),
                                          {rendering.constData(), size_t(rendering.size())});
}

inline rust::Box<elea::bridge::SensorLight> noLight()
{
    return elea::bridge::new_sensor_light(0, 0, {}, "");
}
