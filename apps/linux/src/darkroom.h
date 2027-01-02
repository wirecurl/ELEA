#pragma once

#include "helddown.h"
#include "photolibrary.h"

#include <QImage>
#include <QList>
#include <QObject>
#include <QPointF>
#include <QPointer>
#include <QTimer>

#include <array>
#include <memory>
#include <vector>

// What light and colour make of a photo, for a PhotoPreview. The images share their pixels with whoever has them.
struct DevelopedPhoto
{
    // The photo without its edit but for the spots and what is done about noise and sharpness, in Display P3 when it
    // `isWide`. Whatever is drawn from it is in sRGB.
    QImage photo;
    bool isWide = false;
    // The light that red, green and blue add in it.
    std::array<float, 3> luminance{};
    // The same with the noise and the sharpness of its file, in sRGB.
    QImage healed;
    // Four numbers a texel: the tables of the photo and its masks, as Development::tables has them.
    QImage tables;
    int tableSize = 0;
    // The codes of the light behind the photo; null unless it is drawn from that.
    QImage codes;
    // As Development::relights and relight_places have them; null and empty without any.
    QImage relights;
    int relightSize = 0;
    std::vector<float> relightPlaces;
    // 0 to 1, and in stops.
    float evenLight = 0;
    float exposure = 0;
    // As Darkroom::light_map has it; null until light was evened out.
    QImage lightMap;
    // Texture, clarity and dehazing, -1 to 1.
    std::array<float, 3> detail{};
    // As Darkroom::detail_map has them; null until one of the three was changed, if only by a mask.
    QImage areas;
    QImage fine;
    std::array<float, 4> haze{};
    // As Darkroom::brightness_map has it; null until a mask had a range of it.
    QImage brightness;
    // As Darkroom::tint_map has it; null until a mask had a range of colours.
    QImage tints;
    // As Development::coverage, mask_ranges, mask_inversions, mask_tints and mask_amounts have the masks; empty without any.
    QImage coverage;
    // As Development::subject_maps and mask_subjects have them; null and zeros unless a mask is of the subject or the sky.
    QImage subjects;
    int subjectCount = 0;
    std::vector<float> maskSubjects;
    std::vector<float> maskRanges;
    std::vector<float> maskInversions;
    std::vector<float> maskTints;
    std::vector<float> maskAmounts;
    // The photo in its light and colour in place of all that, when it is drawn without the graphics card.
    QImage drawn;
    // How much of it is how bright, from dark to bright in red, green and blue: outlines within 0 to 1 but for the
    // ground, 1 being nothing.
    QList<QList<QPointF>> histogram;
    // Whether the look is in it, which may be out of reach.
    bool complete = true;
    // What all this is made of.
    std::shared_ptr<const rust::Box<elea::bridge::Development>> development;
};

// Develops one photo on the workers while its light and colour change: coarsely at once, finely as soon as they rest.
// What changed while one was made is skipped but for the last.
class Darkroom : public QObject
{
    Q_OBJECT

public:
    explicit Darkroom(QObject *parent = nullptr);

    void open(PhotoLibrary *library, rust::Box<elea::bridge::Darkroom> room, rust::Box<elea::bridge::Light> light);
    // Puts the same photo in other colours in the place of the one that is open: once it is developed and nothing is held,
    // for what a slider moves must not change by itself.
    void exchange(rust::Box<elea::bridge::Darkroom> room);
    // Puts this light behind the photo that is open, or none, at the same time as above.
    void relight(rust::Box<elea::bridge::SensorLight> light);
    void close();
    // Lets masks be of what the server found in the photo that is open.
    void learnSubject(const elea::bridge::FoundSubject &found);
    void learnPersons(const elea::bridge::FoundPersons &persons);
    void setLight(rust::Box<elea::bridge::Light> light);
    // Has what is needed for a change of detail ready before the first one, which would wait for it.
    void expectDetail();
    // Whether photos are drawn here instead of on the graphics card.
    void setDrawing(bool drawing);
    // Whether a part of the photo is shown close up, where noise and sharpness are looked at. The photo itself then only
    // follows those once they rest.
    void setMagnified(bool magnified);
    // The photo without its edit but for the spots, noise and sharpness, which follow those of the light in a moment;
    // null while none is open.
    std::shared_ptr<const rust::Box<elea::bridge::Darkroom>> room() const;
    // Null until the photo was developed once.
    std::shared_ptr<const DevelopedPhoto> photo() const;

signals:
    void developed();
    // The room has other spots now.
    void retouched();
    // It has the light that it was given, and nothing is held.
    void relit();

private:
    // What takes the place of what the room has; null for what stays.
    struct Next
    {
        std::shared_ptr<const rust::Box<elea::bridge::Darkroom>> room;
        std::shared_ptr<const rust::Box<elea::bridge::SensorLight>> light;
    };

    void exchangeFor(Next next);
    void surveyDetail();
    void develop(bool fine);

    QPointer<PhotoLibrary> m_library;
    // Skips what was made of a photo that was closed since.
    quint64 m_generation = 0;
    std::shared_ptr<const rust::Box<elea::bridge::Darkroom>> m_room;
    std::shared_ptr<const Next> m_next;
    HeldDown m_held;
    std::shared_ptr<const rust::Box<elea::bridge::Light>> m_light;
    bool m_drawing = false;
    bool m_magnified = false;
    bool m_detailExpected = false;
    bool m_busy = false;
    // Whether something changed since the last one was begun.
    bool m_stale = false;
    QTimer m_rest;
    std::shared_ptr<const DevelopedPhoto> m_photo;
};
